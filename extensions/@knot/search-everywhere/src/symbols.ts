// The rows of the Symbols tab: the document's symbols in document order, or
// those matching the query on their name, each with the symbols that contain
// it as its description and its line as the hint.
import { completion, documents } from "knot";
import type { DocumentSymbol, PickerRow } from "knot";
import type { WindowLists } from "./lists.js";

interface Entry {
  readonly symbol: DocumentSymbol;
  /** The names of the symbols containing it, outermost first. */
  readonly parents: readonly string[];
}

function flatten(symbols: readonly DocumentSymbol[], parents: readonly string[] = []): Entry[] {
  return symbols.flatMap((symbol) => [
    { symbol, parents },
    ...flatten(symbol.children, [...parents, symbol.name]),
  ]);
}

/** The 1-based line of each byte offset, found from the text's newlines. */
async function lineFinder(lists: WindowLists): Promise<(offset: number) => number> {
  const snapshot = await lists.editorBuffer!.snapshot();
  const newlines: number[] = [];
  for (let at = snapshot.text.indexOf("\n"); at >= 0; at = snapshot.text.indexOf("\n", at + 1)) newlines.push(at);
  return (offset) => {
    const index = snapshot.utf16OffsetAtByte(offset);
    let low = 0;
    let high = newlines.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (newlines[middle]! < index) low = middle + 1;
      else high = middle;
    }
    return low + 1;
  };
}

/** The rows' IDs are the byte offsets of the symbols' names, where the caret goes. */
export async function symbolRows(lists: WindowLists, text: string): Promise<PickerRow[]> {
  if (lists.current === null || lists.editorBuffer === null) return [];
  const lineAt = await lineFinder(lists);
  const entries = flatten((await documents.symbols(lists.current.id)).symbols);
  const matches =
    text.trim() === ""
      ? entries.map((entry) => ({ entry, ranges: [] as readonly (readonly [number, number])[] }))
      : (await completion.match(text, entries.map(({ symbol }) => symbol.name))).map((match) => ({
          entry: entries[match.index]!,
          ranges: match.ranges,
        }));
  return matches.map(({ entry, ranges }) => ({
    id: String(entry.symbol.nameRange.startByteOffset),
    label: entry.symbol.name,
    icon: `symbol.${entry.symbol.kind}`,
    description: entry.parents.length === 0 ? null : entry.parents.join(" › "),
    hint: `:${lineAt(entry.symbol.nameRange.startByteOffset)}`,
    labelMatches: ranges,
  }));
}
