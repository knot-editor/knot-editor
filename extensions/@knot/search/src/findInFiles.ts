// Find in Files: a picker whose query searches the text of the window's
// roots, with a section per file and a row per matching line. Toggles beside
// the field set case, whole words, and regular expressions, and stay set for
// the next search. Rows fill in as the search finds them. Enter opens the file
// with the match selected; Cmd+Enter opens the search in a results tab, which
// starts with the lines listed and searches on when there may be more.
import { files, workbench, workspaces } from "knot";
import type { CommandContext, PickerToggle } from "knot";
import { CASE, REGEX, WORD } from "./options.js";
import { createPopup } from "./popup.js";
import { openLocated, openResults } from "./resultsTab.js";
import { parseRowId } from "./rows.js";
import { openInTabKey, shortcut } from "./shortcuts.js";

let popup = createPopup(files.searchText);

export function resetPopup() {
  popup = createPopup(files.searchText);
}

function toggles(): PickerToggle[] {
  const toggle = (id: string, icon: string, tooltip: string, letter: string): PickerToggle => ({
    id,
    icon,
    tooltip: `${tooltip} (${shortcut(letter)})`,
    toggled: popup.toggled().includes(id),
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
  popup.restart();
  const result = await workbench.showPicker({
    title: "Find in Files",
    restoreQuery: true,
    toggles: toggles(),
    acceptsQuery: true,
    onQuery: (query, _tab, on) => popup.answers(roots, query, on, key),
  });
  popup.restart();
  if (result.kind === "selected") await openMatch(result.id);
  if (result.kind === "query") {
    const highlighted = result.highlighted === null ? null : parseRowId(result.highlighted);
    const known = popup.listed(result.query, result.toggled);
    const search = { query: result.query, toggled: result.toggled, files: "" };
    await openResults(target.windowTarget, roots, search, highlighted, known);
  }
}
