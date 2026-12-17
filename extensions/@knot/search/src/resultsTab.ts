// The results tab: a search kept as a read-only buffer, with a bar above it
// that changes the search. Typing in the bar or flipping a toggle searches
// again, as Refresh does. A click on a line, or Enter on it, opens its match,
// found again when the file changed since; Next and Previous Result step
// through the matches of the tab used last, from anywhere.
import { buffers, commands, documents, files, settings, windows, workbench } from "knot";
import type {
  CommandContext,
  CompositeInstance,
  CompositeRegistration,
  DocumentId,
  DocumentInfo,
  DocumentPresentation,
  EditorHandle,
  ExtensionBuffer,
  TextSearchResult,
  ViewNodeInfo,
  WindowTarget,
} from "knot";
import { CASE, REGEX, searchFailure, searchOptions, shortcut, WORD } from "./options.js";
import { globs, relocate, render, summary } from "./results.js";
import type { RenderedResults, ResultMatch } from "./results.js";
import type { Match, Source } from "./rows.js";

export const RESULTS_BAR = "search";
export const QUERY_FIELD = "query";
export const FILES_FIELD = "files";
export const REFRESH_RESULTS = "search.refresh-results";
export const NEXT_RESULT = "search.next-result";
export const PREVIOUS_RESULT = "search.previous-result";
export const TOGGLE_RESULTS_OPTION = "search.toggle-results-option";

/** The most lines a results tab lists. */
export const TAB_LIMIT = 10_000;

/** What a results tab searches: the query, the IDs of the toggles that are
 * on, and the text of the files field. */
export type Search = { query: string; toggled: readonly string[]; files: string };

type Tab = {
  composite: CompositeInstance;
  buffer: ExtensionBuffer;
  editor: EditorHandle;
  roots: readonly string[];
  search: Search;
  rendered: RenderedResults | null;
  message: string | null;
  /** The search group of the tab: starting a search cancels the previous one. */
  group: string;
  /** Counts the searches asked for; only the last one's results are shown. */
  generation: number;
  /** Ends when the results shown last are in the buffer. */
  showing: Promise<void>;
  closed: boolean;
};

let tabCount = 0;

let registration: CompositeRegistration | null = null;
const tabs = new Set<Tab>();
/** The tab Next and Previous Result step through: the one used last. */
let last: Tab | null = null;

function titleOf(search: Search) {
  return search.query === "" ? "Find in Files" : `Find: ${search.query}`;
}

function editorsOf(node: ViewNodeInfo): ViewNodeInfo[] {
  return node.children.flatMap((child) => (child.kind === "editor" ? [child] : editorsOf(child)));
}

async function editorOf(composite: CompositeInstance): Promise<EditorHandle> {
  for (const window of await windows.list()) {
    const found = windows.findView(window, composite.target);
    const view = found === null ? undefined : editorsOf(found.view)[0];
    if (view !== undefined) return workbench.editor(view.target);
  }
  throw new Error("the results tab shows no editor");
}

function tabOf(context: CommandContext): Tab | null {
  return [...tabs].find((tab) => tab.composite.target === context.target.viewTarget) ?? null;
}

/** Opens the file or the document of a match and selects the match where
 * `locate` finds it among its lines. A document that was closed opens
 * nothing. */
export async function openLocated(
  source: Source,
  locate: (lines: readonly string[]) => { line: number; start: number; end: number },
) {
  let buffer: DocumentInfo["buffer"];
  let present: DocumentPresentation | null = null;
  try {
    if (source.uri !== null) buffer = (await documents.load(source.uri)).buffer;
    else {
      present = await documents.present(source.document as DocumentId);
      if (present.presentation.buffer === null) return;
      buffer = present.presentation.buffer;
    }
  } catch (error) {
    if ((error as { code?: unknown }).code === "DocumentNotFound") return;
    throw error;
  }
  const lines = (await buffer.snapshot()).text.split("\n").map((line) => line.replace(/\r$/, ""));
  const found = locate(lines);
  const range = await buffer.lineRange(found.line);
  const text = await buffer.snapshot(range);
  const at = (unit: number) => range.startByteOffset + text.byteOffsetAtUtf16(Math.min(unit, text.text.length));
  const selection = { anchor: at(found.start), caret: at(found.end) };
  if (present === null) {
    await documents.open(source.uri!, { selection, reveal: "center" });
    return;
  }
  const editor = await workbench.editor(present.presentation.root.target);
  await editor.setSelection(selection, { reveal: "center", jump: true });
}

async function openResult(match: ResultMatch) {
  await openLocated(match, (lines) => relocate(lines, match));
}

async function showBar(tab: Tab) {
  const toggle = (id: string, icon: string, tooltip: string, letter: string) => ({
    id,
    icon,
    tooltip: `${tooltip} (${shortcut(letter)})`,
    active: tab.search.toggled.includes(id),
    command: { name: TOGGLE_RESULTS_OPTION, arguments: { toggle: id } },
  });
  await tab.editor.openBar(RESULTS_BAR, {
    fields: [
      { id: QUERY_FIELD, placeholder: "Search", text: tab.search.query },
      { id: FILES_FIELD, placeholder: "Files, such as *.rs, !tests", text: tab.search.files },
    ],
    toggles: [
      toggle(CASE, "search.case", "Match Case", "c"),
      toggle(WORD, "search.word", "Whole Word", "w"),
      toggle(REGEX, "search.regex", "Use Regular Expression", "r"),
    ],
    message: tab.message,
    buttons: [
      { id: "previous", icon: "search.previous", tooltip: "Previous Result", command: { name: PREVIOUS_RESULT } },
      { id: "next", icon: "search.next", tooltip: "Next Result", command: { name: NEXT_RESULT } },
      { id: "refresh", icon: "search.refresh", tooltip: "Refresh", command: { name: REFRESH_RESULTS } },
    ],
  });
}

/** Searches again. A search asked for while one runs cancels it, and only the
 * last one's results are shown. */
async function refresh(tab: Tab) {
  const generation = ++tab.generation;
  const outcome = await searchOnce(tab);
  if (outcome === null) return;
  const shown = tab.showing.catch(() => {}).then(() => show(tab, outcome, generation));
  tab.showing = shown;
  await shown;
}

type Outcome = { search: Search; found: TextSearchResult; message: string | null };

/** The results of the tab's search, or null when a later search cancelled it. */
async function searchOnce(tab: Tab): Promise<Outcome | null> {
  const search = tab.search;
  let found = { files: [], more: false } as Outcome["found"];
  let message: string | null = null;
  if (tab.roots.length === 0) message = "Open a folder to search its files";
  else if (search.query !== "") {
    try {
      found = await files.searchText(tab.roots, search.query, {
        ...searchOptions(search.toggled),
        ...globs(search.files),
        limit: TAB_LIMIT,
        group: tab.group,
      });
    } catch (error) {
      if ((error as { code?: unknown }).code === "Cancelled") return null;
      message = searchFailure(error);
      if (message === null) throw error;
    }
  }
  return { search, found, message };
}

async function show(tab: Tab, { search, found, message }: Outcome, generation: number) {
  if (generation !== tab.generation || tab.closed) return;
  const rendered = render(found, tab.roots.length > 1);
  await tab.buffer.setText(rendered.text, { lineActions: rendered.actions });
  const { revision } = await tab.buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
  await tab.buffer.contributions.replace(rendered.contributions, { ifRevision: revision });
  tab.rendered = rendered;
  tab.message = message ?? (search.query === "" ? null : summary(rendered));
  await tab.composite.update({ title: titleOf(search) });
  await showBar(tab);
}

/** Puts the caret on the result line at `index` of the tab's matches. */
async function placeCaret(tab: Tab, index: number) {
  const match = tab.rendered?.matches[index];
  if (match === undefined) return;
  const at = match.range.startByteOffset;
  await tab.editor.setSelection({ anchor: at, caret: at }, { reveal: "center" });
}

/** What the bar says while a search runs. */
export const SEARCHING = "Searching…";

/** Opens a tab searching `roots` for `search`, with the caret on the line of
 * `highlighted` when it lists it, or with the bar's query field focused when
 * the query is empty. The bar shows at once, and so do the `known` results of
 * the same search when given; the tab searches only when they are capped or
 * missing, and replaces them once that search ends. */
export async function openResults(
  window: WindowTarget,
  roots: readonly string[],
  search: Search,
  highlighted: Match | null,
  known: TextSearchResult | null = null,
) {
  if (registration === null) throw new Error("the results tab is not registered");
  const buffer = await buffers.create({ readOnly: true });
  let composite: CompositeInstance;
  try {
    composite = await registration.open({
      target: window,
      title: titleOf(search),
      icon: "search.tab",
      layout: { type: "column", children: [{ type: "editor", buffer }] },
    });
  } catch (error) {
    await buffer[Symbol.asyncDispose]();
    throw error;
  }
  const editor = await editorOf(composite);
  const tab: Tab = {
    composite,
    buffer,
    editor,
    roots,
    search,
    rendered: null,
    message: null,
    group: `results:${tabCount++}`,
    generation: 0,
    showing: Promise.resolve(),
    closed: false,
  };
  tabs.add(tab);
  last = tab;
  editor.onDidClose(async () => {
    tab.closed = true;
    tabs.delete(tab);
    if (last === tab) last = null;
    await buffer[Symbol.asyncDispose]();
  });
  await editor.onDidEditBar(async (edit) => {
    if (edit.bar !== RESULTS_BAR) return;
    tab.search = { ...tab.search, query: edit.fields[QUERY_FIELD] ?? "", files: edit.fields[FILES_FIELD] ?? "" };
    await refresh(tab);
  });
  if (search.query === "") {
    await showBar(tab);
    await refresh(tab);
    await editor.focusBarField(RESULTS_BAR, QUERY_FIELD);
    return;
  }
  if (known === null) {
    tab.message = SEARCHING;
    await showBar(tab);
    await refresh(tab);
    await placeHighlighted(tab, highlighted);
    return;
  }
  const shown = show(tab, { search, found: known, message: known.more ? SEARCHING : null }, tab.generation);
  tab.showing = shown;
  await shown;
  await placeHighlighted(tab, highlighted);
  if (!known.more) return;
  const { caret } = await editor.selection();
  await refresh(tab);
  // Keeps the caret on the highlighted match unless the reader moved it or
  // changed the search meanwhile.
  if (tab.closed || tab.search !== search || (await editor.selection()).caret !== caret) return;
  await placeHighlighted(tab, highlighted);
}

/** Puts the caret on the line of `highlighted` when the tab lists it, else on
 * the first match. */
async function placeHighlighted(tab: Tab, highlighted: Match | null) {
  const index = (tab.rendered?.matches ?? []).findIndex(
    ({ match }) =>
      match.uri === highlighted?.uri && match.document === highlighted?.document && match.line === highlighted.line,
  );
  await placeCaret(tab, Math.max(index, 0));
}

/** Moves the caret of the tab used last to its next or previous result,
 * wrapping, and opens that result. */
async function step(context: CommandContext, forward: boolean) {
  const tab = tabOf(context) ?? last;
  if (tab === null || tab.closed || tab.rendered === null) commands.unavailable();
  last = tab;
  const { matches } = tab.rendered;
  if (matches.length === 0) return;
  const line = await tab.buffer.lineAt((await tab.editor.selection()).caret);
  let index = forward ? matches.findIndex((match) => match.line > line) : -1;
  if (!forward) {
    for (let candidate = matches.length - 1; candidate >= 0 && index < 0; candidate--) {
      if (matches[candidate]!.line < line) index = candidate;
    }
  }
  if (index < 0) index = forward ? 0 : matches.length - 1;
  await placeCaret(tab, index);
  await openResult(matches[index]!.match);
}

async function toggle(context: CommandContext) {
  const tab = tabOf(context);
  const id = (context.arguments as { toggle?: unknown } | null)?.toggle;
  if (tab === null || typeof id !== "string") commands.unavailable();
  const toggled = tab.search.toggled.includes(id)
    ? tab.search.toggled.filter((other) => other !== id)
    : [...tab.search.toggled, id];
  tab.search = { ...tab.search, toggled };
  await refresh(tab);
}

export async function startResults() {
  tabs.clear();
  last = null;
  registration = await workbench.registerComposite({ id: "search.results" });
  await settings.set("editor.gutter", false, { view: "search.results" });
  await commands.register(
    "search.open-result",
    async (context) => {
      last = tabOf(context) ?? last;
      await openResult(context.arguments as ResultMatch);
    },
    { title: "Open Search Result", palette: false },
  );
  await commands.register(
    REFRESH_RESULTS,
    async (context) => {
      const tab = tabOf(context);
      if (tab === null) commands.unavailable();
      await refresh(tab);
    },
    { title: "Search: Refresh Results", description: "Search again for the results tab's search." },
  );
  await commands.register(NEXT_RESULT, (context) => step(context, true), {
    title: "Search: Next Result",
    description: "Open the next match of the last results tab.",
  });
  await commands.register(PREVIOUS_RESULT, (context) => step(context, false), {
    title: "Search: Previous Result",
    description: "Open the previous match of the last results tab.",
  });
  await commands.register(TOGGLE_RESULTS_OPTION, toggle, { title: "Search: Toggle Option", palette: false });
}
