// Find in Files: a picker whose query searches the text of the window's
// roots, with a section per file and a row per matching line. Toggles beside
// the field set case, whole words, and regular expressions, and stay set for
// the next search. Enter opens the file with the match selected.
import { documents, files, workbench, workspaces } from "knot";
import type { CommandContext, PickerToggle } from "knot";
import { answerFor, messageAnswer, parseRowId } from "./rows.js";

/** The most lines the picker lists. */
export const POPUP_LIMIT = 200;

export const CASE = "case";
export const WORD = "word";
export const REGEX = "regex";

/** The toggles on in the last search. */
let toggled: readonly string[] = [];

export function resetToggles() {
  toggled = [];
}

function toggles(shortcut: (letter: string) => string): PickerToggle[] {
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

function invalidQuery(error: unknown): string | null {
  const host = error as { code?: string; details?: { message?: string } };
  return host.code === "InvalidQuery" ? (host.details?.message ?? "Invalid regular expression") : null;
}

/** Opens the match's file and selects the match. */
async function openMatch(id: string) {
  const match = parseRowId(id);
  if (match === null) return;
  const opened = await documents.open(match.uri);
  const buffer = opened.presentation.buffer;
  if (buffer === null) return;
  const lines = await buffer.lineCount();
  const range = await buffer.lineRange(Math.min(match.line, lines - 1));
  const text = await buffer.snapshot(range);
  const start = range.startByteOffset + text.byteOffsetAtUtf16(Math.min(match.start, text.text.length));
  const end = range.startByteOffset + text.byteOffsetAtUtf16(Math.min(match.end, text.text.length));
  const editor = await workbench.editor(opened.presentation.root.target);
  await editor.setSelection({ anchor: start, caret: end }, { reveal: "center" });
}

export async function findInFiles({ target }: CommandContext, shortcut: (letter: string) => string) {
  const workspace = await workspaces.get(target.windowTarget);
  const roots = (workspace?.roots ?? []).map((root) => root.uri);
  const result = await workbench.showPicker({
    title: "Find in Files",
    toggles: toggles(shortcut),
    onQuery: async (query, _tab, on) => {
      toggled = on;
      if (roots.length === 0) return messageAnswer("Open a folder to search its files");
      if (query === "") return [];
      try {
        const found = await files.searchText(roots, query, {
          caseSensitive: on.includes(CASE),
          wholeWord: on.includes(WORD),
          regex: on.includes(REGEX),
          limit: POPUP_LIMIT,
        });
        return found.files.length === 0 ? messageAnswer("No matches") : answerFor(found, roots.length > 1);
      } catch (error) {
        const message = invalidQuery(error);
        if (message === null) throw error;
        return messageAnswer(message);
      }
    },
  });
  if (result.kind === "selected") await openMatch(result.id);
}
