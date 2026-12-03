// The outline's rows: a document's symbols as a tree, each row's ID the path
// of its names (with the occurrence among equal siblings), so a row keeps its
// ID, and its expansion, while the text around it changes.
import type { DocumentSymbol, TreeItem } from "knot";

export const VIEW_ID = "builtin.outline";
export const GO_TO_SYMBOL = "outline.go-to-symbol";
const MESSAGE_ID = "message";

/** The IDs of `symbols` below the row `parent`, in order. */
function siblingIds(symbols: readonly DocumentSymbol[], parent: string): string[] {
  const seen = new Map<string, number>();
  return symbols.map(({ name }) => {
    const occurrence = seen.get(name) ?? 0;
    seen.set(name, occurrence + 1);
    return `${parent}/${name}#${occurrence}`;
  });
}

function item(symbol: DocumentSymbol, id: string): TreeItem {
  return {
    id,
    label: symbol.name,
    icon: `symbol.${symbol.kind}`,
    collapsibleState: symbol.children.length === 0 ? "none" : "expanded",
    command: GO_TO_SYMBOL,
    arguments: { offset: symbol.nameRange.startByteOffset },
  };
}

function message(label: string): TreeItem {
  return { id: MESSAGE_ID, label, muted: true, collapsibleState: "none" };
}

/** The rows below `parentId` (null for the top level): the symbols of an
 * editor, or a message when it has none or the window has no editor. */
export function childRows(symbols: readonly DocumentSymbol[] | null, parentId: string | null): TreeItem[] {
  if (parentId === null && symbols === null) return [message("No editor")];
  if (parentId === null && symbols!.length === 0) return [message("No symbols")];
  let level = symbols ?? [];
  let parent = "";
  while (parentId !== null && parentId !== parent) {
    const ids = siblingIds(level, parent);
    const next = ids.findIndex((id) => parentId === id || parentId.startsWith(`${id}/`));
    if (next < 0) return [];
    level = level[next]!.children;
    parent = ids[next]!;
  }
  const ids = siblingIds(level, parent);
  return level.map((symbol, index) => item(symbol, ids[index]!));
}

/** The IDs from the top level down to the innermost symbol whose range holds
 * `offset`; empty when none does. */
export function pathAt(symbols: readonly DocumentSymbol[], offset: number): string[] {
  const path: string[] = [];
  let level = symbols;
  let parent = "";
  for (;;) {
    const ids = siblingIds(level, parent);
    const found = level.findIndex(({ range }) => range.startByteOffset <= offset && offset <= range.endByteOffset);
    if (found < 0) return path;
    parent = ids[found]!;
    path.push(parent);
    level = level[found]!.children;
  }
}
