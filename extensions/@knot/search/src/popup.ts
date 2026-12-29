// What the popup of Find in Files answers its queries with: the lines found so
// far as a search runs, after a pause in the typing.
import type { files, PickerAnswer, TextSearchFile, TextSearchResult } from "knot";
import { sameToggles, searchFailure, searchOptions, TYPING_DELAY_MS } from "./options.js";
import { answerFor, messageAnswer, searchingFooter } from "./rows.js";

/** The most lines the picker lists. */
export const POPUP_LIMIT = 200;

/** How long a search runs without a match before the popup drops the previous
 * query's rows and says it is searching: a quick search replaces them at once,
 * without flicker. */
export const SEARCHING_DELAY_MS = 150;

/** The search group of the popup: a query cancels the one before it. */
export const POPUP_GROUP = "popup";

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

/** The popups of one window after another, over `searchText`. */
export function createPopup(searchText: typeof files.searchText) {
  /** The query the open popup asked for last, and how many it asked for: a
   * query no longer the last does not search. */
  let asked: { query: string | null; count: number } = { query: null, count: 0 };
  /** The toggles on in the last search. */
  let toggled: readonly string[] = [];
  /** The results the popup lists, with the search that found them. Their `more`
   * is also true while that search runs. */
  let listed: { query: string; toggled: readonly string[]; result: TextSearchResult } | null = null;

  /** Searches `roots`, answering with all the lines found so far as each batch
   * arrives, and once more when the search ends. A search slow to find its
   * first match answers without rows meanwhile. A typed query waits for a
   * pause in the typing first; a flipped toggle and the query the popup opens
   * with do not. */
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
    const batches = searchText(roots, query, options)[Symbol.asyncIterator]();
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

  return {
    answers,
    /** The toggles on in the last search. */
    toggled: () => toggled,
    /** Starts over for a popup opening or closing: a query still waiting for
     * a pause in the typing is not searched. */
    restart() {
      asked = { query: null, count: asked.count + 1 };
    },
    /** The results listed for this search, or null when others are listed. */
    listed(query: string, on: readonly string[]): TextSearchResult | null {
      return listed !== null && listed.query === query && sameToggles(listed.toggled, on) ? listed.result : null;
    },
  };
}
