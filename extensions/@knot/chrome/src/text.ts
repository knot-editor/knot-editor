// The text the status bar items show.
import { errorCode } from "knot";
import type {
  Buffer, DocumentInfo, EditorHandle, EditorSelectionWithLines, LanguageInfo, TextSnapshot,
} from "knot";

/** Selections up to this many bytes are counted in characters; larger ones
 * would send the whole selection to JavaScript on every change. */
export const COUNT_LIMIT = 1 << 20;

/** The 1-based column of a byte offset in a line's text, counted in Unicode
 * scalar values with a tab as one, as Go to Line reads columns. */
export function columnAt(text: string, offset: number): number {
  let bytes = 0;
  let column = 1;
  for (const character of text) {
    if (bytes >= offset) break;
    const code = character.codePointAt(0)!;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
    column++;
  }
  return column;
}

/** The selection's size: its characters when the selection is small, else
 * its size in kilobytes. */
export function selectionSize(text: TextSnapshot | null, bytes: number): string {
  if (text !== null) return `${[...text.text].length} selected`;
  return `${Math.round(bytes / 1024)} KB selected`;
}

export function positionText(line: number, column: number, selected: string | null): string {
  return `Ln ${line}, Col ${column}${selected === null ? "" : ` (${selected})`}`;
}

/** The position item's text for an editor, from `selection` when the caller
 * already has it, or null once the editor or document has closed: the
 * presentation event that follows moves the window to its new target. */
export async function positionOf(
  handle: EditorHandle,
  buffer: Buffer,
  selection?: EditorSelectionWithLines,
): Promise<string | null> {
  try {
    const { anchor, caret, line, lines } = selection ?? await handle.selection({ lines: 0 });
    const { text, startByteOffset } = lines.find((item) => item.line === line)!;
    const column = columnAt(text, caret - startByteOffset);
    if (anchor === caret) return positionText(line + 1, column, null);
    const bytes = Math.abs(caret - anchor);
    const selected =
      bytes <= COUNT_LIMIT
        ? await buffer.snapshot({
            startByteOffset: Math.min(anchor, caret),
            endByteOffset: Math.max(anchor, caret),
          })
        : null;
    return positionText(line + 1, column, selectionSize(selected, bytes));
  } catch (error) {
    const code = errorCode(error);
    if (code !== "InvalidTarget" && code !== "BufferClosed") throw error;
    return null;
  }
}

export function indentationText(indentation: DocumentInfo["indentation"]): string {
  const { style, indentSize, tabSize } = indentation;
  if (indentSize !== tabSize) return `Indent: ${indentSize}, Tab: ${tabSize}`;
  return `${style === "tabs" ? "Tab Size" : "Spaces"}: ${indentSize}`;
}

export function languageText(id: string, languages: readonly LanguageInfo[]): string {
  if (id === "plaintext") return "Plain Text";
  return languages.find((language) => language.id === id)?.name ?? id;
}
