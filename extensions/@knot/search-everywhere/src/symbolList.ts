// The document's symbols as one list, and the row of each.
import type { DocumentSymbol, PickerRow, TextSnapshot } from "knot";

export interface Entry {
  readonly symbol: DocumentSymbol;
  /** The names of the symbols containing it, outermost first. */
  readonly parents: readonly string[];
}

export function flatten(symbols: readonly DocumentSymbol[], parents: readonly string[] = []): Entry[] {
  return symbols.flatMap((symbol) => [
    { symbol, parents },
    ...flatten(symbol.children, [...parents, symbol.name]),
  ]);
}

/** The 1-based line of each byte offset, found from the text's newlines. */
export function lineFinder(snapshot: Pick<TextSnapshot, "text" | "utf16OffsetAtByte">): (offset: number) => number {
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

/** A row ID is the byte offset of the symbol's name, where the caret goes. */
export function symbolRow(
  { symbol, parents }: Entry,
  ranges: readonly (readonly [number, number])[],
  line: number,
): PickerRow {
  return {
    id: String(symbol.nameRange.startByteOffset),
    label: symbol.name,
    icon: `symbol.${symbol.kind}`,
    description: parents.length === 0 ? null : parents.join(" › "),
    hint: `:${line}`,
    labelMatches: ranges,
  };
}
