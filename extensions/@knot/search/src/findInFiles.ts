// Find in Files: a picker whose query searches the text of the window's
// roots, with a section per file and a row per matching line. Toggles beside
// the field set case, whole words, and regular expressions, and stay set for
// the next search. Enter opens the file with the match selected; Cmd+Enter
// opens the search in a results tab, which starts with the lines listed.
import { files, workbench, workspaces } from "knot";
import type { CommandContext, PickerToggle, TextSearchResult } from "knot";
import { CASE, openInTabKey, REGEX, searchFailure, searchOptions, shortcut, WORD } from "./options.js";
import { openLocated, openResults } from "./resultsTab.js";
import { answerFor, messageAnswer, parseRowId } from "./rows.js";

/** The most lines the picker lists. */
export const POPUP_LIMIT = 200;

/** The search group of the popup: a query cancels the one before it. */
const POPUP_GROUP = "popup";

/** The toggles on in the last search. */
let toggled: readonly string[] = [];

/** The results the popup lists, with the search that found them. */
let listed: { query: string; toggled: readonly string[]; result: TextSearchResult } | null = null;

/** Whether two lists of toggle IDs turn on the same toggles. */
function sameToggles(a: readonly string[], b: readonly string[]) {
  return a.length === b.length && a.every((id) => b.includes(id));
}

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

export async function findInFiles({ target }: CommandContext) {
  const workspace = await workspaces.get(target.windowTarget);
  const roots = (workspace?.roots ?? []).map((root) => root.uri);
  const key = openInTabKey();
  const result = await workbench.showPicker({
    title: "Find in Files",
    restoreQuery: true,
    toggles: toggles(),
    acceptsQuery: true,
    onQuery: async (query, _tab, on) => {
      toggled = on;
      listed = null;
      if (roots.length === 0) return messageAnswer("Open a folder to search its files");
      if (query === "") return { rows: [], footer: `${key} Open a search tab` };
      try {
        const found = await files.searchText(roots, query, { ...searchOptions(on), limit: POPUP_LIMIT, group: POPUP_GROUP });
        listed = { query, toggled: on, result: found };
        if (found.files.length === 0) return messageAnswer("No matches");
        return answerFor(found, roots.length > 1, key);
      } catch (error) {
        const message = searchFailure(error);
        if (message === null) throw error;
        return messageAnswer(message);
      }
    },
  });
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
