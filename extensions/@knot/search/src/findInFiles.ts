// Find in Files: a picker whose query searches the text of the window's
// roots, with a section per file and a row per matching line. Toggles beside
// the field set case, whole words, and regular expressions, and stay set for
// the next search. Rows fill in as the search finds them. Enter opens the file
// with the match selected; Cmd+Enter opens the search in a results tab, which
// starts with the lines listed and searches on when there may be more.
import { files, workbench, workspaces } from "knot";
import type { CommandContext, PickerAnswer, PickerToggle, TextSearchFile, TextSearchResult } from "knot";
import { CASE, openInTabKey, REGEX, sameToggles, searchFailure, searchOptions, shortcut, WORD } from "./options.js";
import { openLocated, openResults } from "./resultsTab.js";
import { answerFor, messageAnswer, parseRowId, searchingFooter } from "./rows.js";

/** The most lines the picker lists. */
export const POPUP_LIMIT = 200;

/** How long the query stays unchanged before the popup searches for it, so
 * typing a word does not search for each of its letters. */
export const TYPING_DELAY_MS = 150;

/** How long a search runs without a match before the popup drops the previous
 * query's rows and says it is searching: a quick search replaces them at once,
 * without flicker. */
export const SEARCHING_DELAY_MS = 150;

/** The search group of the popup: a query cancels the one before it. */
const POPUP_GROUP = "popup";

/** The query the open popup asked for last, and how many it asked for: a query
 * no longer the last does not search. */
let asked: { query: string | null; count: number } = { query: null, count: 0 };

/** The toggles on in the last search. */
let toggled: readonly string[] = [];

/** The results the popup lists, with the search that found them. Their `more`
 * is also true while that search runs. */
let listed: { query: string; toggled: readonly string[]; result: TextSearchResult } | null = null;

export function resetToggles() {
  toggled = [];
}

function toggles(): PickerToggle[] {
  const toggle = (id: string, icon: string, tooltip: string, letter: string): PickerToggle => ({
    id,
    icon,
    tooltip: `${tooltip} (${shortcut(letter)})`,
    toggled: toggled.includes(id),
  });
  return [
    toggle(CASE, "search.case", "Match Case", "c"),
    toggle(WORD, "search.word", "Whole Word", "w"),
    toggle(REGEX, "search.regex", "Use Regular Expression", "r"),
  ];
}

/** Opens the match's file and selects the match. */
async function openMatch(id: string) {
  const match = parseRowId(id);
  if (match === null) return;
  await openLocated(match, (lines) => ({ line: Math.min(match.line, lines.length - 1), start: match.start, end: match.end }));
}

/** Whether `work` is still pending after `delay` milliseconds. */
async function outlasts(work: Promise<unknown>, delay: number): Promise<boolean> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<true>((resolve) => (timer = setTimeout(() => resolve(true), delay)));
  try {
    return await Promise.race([work.then(() => false), late]);
  } finally {
    clearTimeout(timer);
  }
}

/** Searches `roots`, answering with all the lines found so far as each batch
 * arrives, and once more when the search ends. A search slow to find its first
 * match answers without rows meanwhile. A typed query waits for a pause in the
 * typing first; a flipped toggle and the query the popup opens with do not. */
async function* answers(
  roots: readonly string[],
  query: string,
  on: readonly string[],
  key: string,
): AsyncGenerator<PickerAnswer> {
  toggled = on;
  listed = null;
  const typed = asked.query !== null && asked.query !== query;
  const count = asked.count + 1;
  asked = { query, count };
  if (roots.length === 0) return yield messageAnswer("Open a folder to search its files");
  if (query === "") return yield { rows: [], footer: `${key} Open a search tab` };
  if (typed) {
    await new Promise<void>((resolve) => setTimeout(resolve, TYPING_DELAY_MS));
    if (count !== asked.count) return;
  }
  const found: TextSearchFile[] = [];
  let more = false;
  const list = (result: TextSearchResult, searching: boolean) => {
    listed = { query, toggled: on, result };
    return answerFor(result, roots.length > 1, key, searching);
  };
  const options = { ...searchOptions(on), limit: POPUP_LIMIT, group: POPUP_GROUP };
  const batches = files.searchText(roots, query, options)[Symbol.asyncIterator]();
  try {
    const first = batches.next();
    // A failure while the answer below shows is thrown by the await after it.
    first.catch(() => {});
    if (await outlasts(first, SEARCHING_DELAY_MS)) yield { rows: [], footer: searchingFooter(key) };
    for (let step = await first; step.done !== true; step = await batches.next()) {
      found.push(...step.value.files);
      more = step.value.more;
      if (found.length > 0) yield list({ files: [...found], more: true }, true);
    }
  } catch (error) {
    const message = searchFailure(error);
    if (message === null) throw error;
    return yield messageAnswer(message);
  } finally {
    await batches.return?.();
  }
  yield found.length === 0 ? messageAnswer("No matches") : list({ files: found, more }, false);
}

export async function findInFiles({ target }: CommandContext) {
  const workspace = await workspaces.get(target.windowTarget);
  const roots = (workspace?.roots ?? []).map((root) => root.uri);
  const key = openInTabKey();
  asked = { query: null, count: asked.count + 1 };
  const result = await workbench.showPicker({
    title: "Find in Files",
    restoreQuery: true,
    toggles: toggles(),
    acceptsQuery: true,
    onQuery: (query, _tab, on) => answers(roots, query, on, key),
  });
  asked = { query: null, count: asked.count + 1 };
  if (result.kind === "selected") await openMatch(result.id);
  if (result.kind === "query") {
    const highlighted = result.highlighted === null ? null : parseRowId(result.highlighted);
    const known =
      listed !== null && listed.query === result.query && sameToggles(listed.toggled, result.toggled)
        ? listed.result
        : null;
    const search = { query: result.query, toggled: result.toggled, files: "" };
    await openResults(target.windowTarget, roots, search, highlighted, known);
  }
}
