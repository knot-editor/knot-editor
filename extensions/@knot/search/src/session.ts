// The search of one results tab: it fills the tab's buffer and bar as results
// arrive, and keeps the caret where the reader left it.
import { errorCode, utf8Length } from "knot";
import type {
  CompositeInstance,
  EditorHandle,
  ExtensionBuffer,
  files,
  TextSearchFile,
} from "knot";
import { sameToggles, SEARCHING, searchFailure, searchOptions, TYPING_DELAY_MS } from "./options.js";
import { globs, render, stepIndex, summary } from "./results.js";
import type { RenderedResults, ResultMatch } from "./results.js";
import type { Match } from "./rows.js";

/** The most lines a results tab lists. */
export const TAB_LIMIT = 1_000;

/** What a results tab searches: the query, the IDs of the toggles that are
 * on, and the text of the files field. */
export type Search = { query: string; toggled: readonly string[]; files: string };

/** The match highlighted in the popup, and where the tab last put the caret: a
 * caret found elsewhere was moved by the reader and stays there. */
type Arriving = { highlighted: Match | null; caret: number };

export type Tab = {
  /** What the tab searches with and how it shows its bar. */
  searchText: typeof files.searchText;
  showBar: () => Promise<void>;
  composite: Pick<CompositeInstance, "target" | "update">;
  buffer: Pick<ExtensionBuffer, "setText" | "snapshot" | "lineAt"> & {
    contributions: Pick<ExtensionBuffer["contributions"], "replace">;
  };
  editor: Pick<EditorHandle, "selection" | "setSelection">;
  roots: readonly string[];
  search: Search;
  rendered: RenderedResults | null;
  /** The search whose results the tab shows, and how many lines they list. */
  shown: { search: Search; lines: number } | null;
  /** The match to put the caret on while the first results arrive. */
  arriving: Arriving | null;
  message: string | null;
  /** The search group of the tab: starting a search cancels the previous one. */
  group: string;
  /** Counts the searches asked for; only the last one's results are shown. */
  generation: number;
  /** Ends when the results shown last are in the buffer. */
  showing: Promise<void>;
  /** Runs until the typing in the bar pauses, then searches. */
  typing: ReturnType<typeof setTimeout> | undefined;
  closed: boolean;
};

/** Searches again, filling the tab as results arrive. A search asked for while
 * one runs cancels it, and only the last one's results are shown. The results
 * of another search stay until the first batch; those of the same search until
 * more lines are found than they list, or until the end. */
export async function refresh(tab: Tab) {
  clearTimeout(tab.typing);
  const generation = ++tab.generation;
  const search = tab.search;
  const current = () => generation === tab.generation && !tab.closed;
  const update = (change: () => Promise<void>) => {
    const done = tab.showing
      .catch(() => {})
      .then(async () => {
        if (current()) await change();
      });
    tab.showing = done;
    return done;
  };
  const kept = tab.shown !== null && sameSearch(tab.shown.search, search) ? tab.shown.lines : -1;
  const found: TextSearchFile[] = [];
  const rendered = (more: boolean) => render({ files: found, more }, tab.roots.length > 1);
  const fill = (results: RenderedResults, message: string) =>
    update(() => (results.matches.length > kept ? show(tab, search, results, message) : say(tab, message)));
  let more = false;
  let message: string | null = null;
  try {
    if (tab.roots.length === 0) message = "Open a folder to search its files";
    else if (search.query !== "") {
      await update(() => say(tab, SEARCHING));
      const batches = tab.searchText(tab.roots, search.query, {
        ...searchOptions(search.toggled),
        ...globs(search.files),
        limit: TAB_LIMIT,
        group: tab.group,
      });
      for await (const batch of batches) {
        if (!current()) return;
        found.push(...batch.files);
        more = batch.more;
        const results = rendered(false);
        await fill(results, results.files === 0 ? SEARCHING : `${SEARCHING} ${summary(results)}`);
      }
    }
  } catch (error) {
    if (!current() || errorCode(error) === "Cancelled") return;
    message = searchFailure(error);
    if (message === null) {
      await fill(rendered(false), "Search failed");
      throw error;
    }
  }
  const results = rendered(more);
  await update(async () => {
    await show(tab, search, results, message ?? (search.query === "" ? null : summary(results)));
    tab.arriving = null;
  });
}

function sameSearch(a: Search, b: Search) {
  return a.query === b.query && a.files === b.files && sameToggles(a.toggled, b.toggled);
}

/** Makes `search` what the next `refresh` searches for. */
export function changeSearch(tab: Tab, search: Search) {
  tab.search = search;
  tab.arriving = null;
}

/** Shows `message` in the bar. */
async function say(tab: Tab, message: string | null) {
  tab.message = message;
  await tab.showBar();
}

export async function show(tab: Tab, search: Search, rendered: RenderedResults, message: string | null) {
  const previous = tab.rendered?.text ?? "";
  tab.shown = { search, lines: rendered.matches.length };
  const { anchor, caret } = await tab.editor.selection();
  if (tab.arriving !== null && tab.arriving.caret !== caret) tab.arriving = null;
  await tab.buffer.setText(rendered.text, { lineActions: rendered.actions });
  // A caret at the end of the text moves along with what is appended there.
  const appended = previous !== "" && rendered.text !== previous && rendered.text.startsWith(previous);
  if (appended && anchor === caret && caret === utf8Length(previous)) await tab.editor.setSelection({ anchor, caret });
  const { revision } = await tab.buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
  await tab.buffer.contributions.replace(rendered.contributions, { ifRevision: revision });
  tab.rendered = rendered;
  if (tab.arriving !== null) await placeArriving(tab, tab.arriving);
  await tab.composite.update({ title: titleOf(search) });
  await say(tab, message);
}

/** Puts the caret on the result line at `index` of the tab's matches. */
async function placeCaret(tab: Tab, index: number) {
  const match = tab.rendered?.matches[index];
  if (match === undefined) return;
  const at = match.range.startByteOffset;
  await tab.editor.setSelection({ anchor: at, caret: at }, { reveal: "center" });
}

/** Moves the caret to the next or previous match, wrapping, and returns that
 * match, or null when the tab lists none. */
export async function step(tab: Tab, forward: boolean): Promise<ResultMatch | null> {
  const matches = tab.rendered?.matches ?? [];
  if (matches.length === 0) return null;
  // The reader moves the caret now, so results still arriving leave it alone.
  tab.arriving = null;
  const line = await tab.buffer.lineAt((await tab.editor.selection()).caret);
  const index = stepIndex(matches, line, forward);
  await placeCaret(tab, index);
  return matches[index]!.match;
}

/** Takes what was typed in the bar, and searches once the typing pauses. */
export function typed(tab: Tab, query: string, files: string) {
  changeSearch(tab, { ...tab.search, query, files });
  clearTimeout(tab.typing);
  tab.typing = setTimeout(() => refresh(tab), TYPING_DELAY_MS);
}

/** Puts the caret on the line of the highlighted match when the tab lists it,
 * else on the first match. */
async function placeArriving(tab: Tab, arriving: Arriving) {
  const { highlighted } = arriving;
  const matches = tab.rendered?.matches ?? [];
  const index = matches.findIndex(
    ({ match }) =>
      match.uri === highlighted?.uri && match.document === highlighted?.document && match.line === highlighted.line,
  );
  const at = matches[Math.max(index, 0)]?.range.startByteOffset;
  const { caret } = await tab.editor.selection();
  if (tab.arriving !== arriving) return;
  if (at !== undefined && caret !== at) await placeCaret(tab, Math.max(index, 0));
  arriving.caret = at ?? arriving.caret;
}

export function titleOf(search: Search) {
  return search.query === "" ? "Find in Files" : `Find: ${search.query}`;
}
