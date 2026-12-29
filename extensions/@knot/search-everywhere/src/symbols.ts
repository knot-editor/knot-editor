// The rows of the Symbols tab: the document's symbols in document order, or
// those matching the query on their name, each with the symbols that contain
// it as its description and its line as the hint.
import { completion, documents } from "knot";
import type { PickerRow } from "knot";
import type { WindowLists } from "./lists.js";
import { flatten, lineFinder, symbolRow } from "./symbolList.js";

/** The rows' IDs are the byte offsets of the symbols' names, where the caret goes. */
export async function symbolRows(lists: WindowLists, text: string): Promise<PickerRow[]> {
  if (lists.current === null || lists.editorBuffer === null) return [];
  const lineAt = lineFinder(await lists.editorBuffer.snapshot());
  const entries = flatten((await documents.symbols(lists.current.id)).symbols);
  const matches =
    text.trim() === ""
      ? entries.map((entry) => ({ entry, ranges: [] as readonly (readonly [number, number])[] }))
      : (await completion.match(text, entries.map(({ symbol }) => symbol.name))).map((match) => ({
          entry: entries[match.index]!,
          ranges: match.ranges,
        }));
  return matches.map(({ entry, ranges }) => symbolRow(entry, ranges, lineAt(entry.symbol.nameRange.startByteOffset)));
}
