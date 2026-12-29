import assert from "node:assert/strict";
import { test } from "node:test";
import type { DocumentSymbol, SymbolKind } from "knot";
import { flatten, lineFinder, symbolRow } from "../src/symbolList.js";

const range = { startByteOffset: 0, endByteOffset: 0 };

function symbol(name: string, kind: SymbolKind, at: number, children: DocumentSymbol[] = []): DocumentSymbol {
  return { name, kind, range, nameRange: { startByteOffset: at, endByteOffset: at + name.length }, children };
}

test("symbols list in document order, each with the symbols containing it and its line", () => {
  const text = "impl Shape {\n  fn area() {}\n}\n";
  const lineAt = lineFinder({ text, utf16OffsetAtByte: (offset) => offset });
  const entries = flatten([symbol("Shape", "implementation", 5, [symbol("area", "method", 18)])]);
  const rows = entries.map((entry) => symbolRow(entry, [], lineAt(entry.symbol.nameRange.startByteOffset)));
  assert.deepEqual(rows.map((row) => [row.label, row.icon, row.description, row.hint]), [
    ["Shape", "symbol.implementation", null, ":1"],
    ["area", "symbol.method", "Shape", ":2"],
  ]);
});
