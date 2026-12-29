import assert from "node:assert/strict";
import { test } from "node:test";
import type { DocumentSymbol, SymbolKind } from "knot";
import { childRows, GO_TO_SYMBOL, pathAt } from "../src/rows.js";

// A struct with two methods in an impl, then a function, as a Rust file would give.
const TEXT = "struct Shape {}\nimpl Shape {\n  fn area() {}\n  fn name() {}\n}\nfn main() {}\n";
const at = (name: string, from = 0) => TEXT.indexOf(name, from);
const range = (startByteOffset: number, endByteOffset: number) => ({ startByteOffset, endByteOffset });

function symbol(name: string, kind: SymbolKind, from: number, to: number, children: DocumentSymbol[] = []): DocumentSymbol {
  const start = at(name, from);
  return { name, kind, range: range(from, to), nameRange: range(start, start + name.length), children };
}

const SYMBOLS = [
  symbol("Shape", "struct", 0, 15),
  symbol("Shape", "implementation", 16, 62, [symbol("area", "method", 31, 44), symbol("name", "method", 47, 60)]),
  symbol("main", "function", 63, 75),
];

const rows = (symbols: readonly DocumentSymbol[] | null, parent: string | null = null) => childRows(symbols, parent);

test("the symbols are a tree of their kinds' icons", () => {
  const top = rows(SYMBOLS);
  assert.deepEqual(top.map((row) => [row.label, row.icon, row.collapsibleState]), [
    ["Shape", "symbol.struct", "none"],
    ["Shape", "symbol.implementation", "expanded"],
    ["main", "symbol.function", "none"],
  ]);
  assert.notEqual(top[0]!.id, top[1]!.id);
  assert.deepEqual(rows(SYMBOLS, top[1]!.id).map((row) => [row.label, row.icon]), [
    ["area", "symbol.method"],
    ["name", "symbol.method"],
  ]);
  assert.equal(top[2]!.command, GO_TO_SYMBOL);
  assert.deepEqual(top[2]!.arguments, { offset: at("main") });
});

test("no editor, or no symbols, shows a message", () => {
  assert.deepEqual(rows(null).map((row) => row.label), ["No editor"]);
  assert.deepEqual(rows([]).map((row) => row.label), ["No symbols"]);
});

test("the path at an offset ends at the innermost symbol around it", () => {
  const top = rows(SYMBOLS);
  const [area] = rows(SYMBOLS, top[1]!.id);
  assert.deepEqual(pathAt(SYMBOLS, at("area")), [top[1]!.id, area!.id]);
  assert.deepEqual(pathAt(SYMBOLS, at("main")), [top[2]!.id]);
  assert.deepEqual(pathAt(SYMBOLS, 100), []);
});

test("a row keeps its ID when the text before it changes", () => {
  const moved = SYMBOLS.map((entry) => ({ ...entry, range: range(entry.range.startByteOffset + 1, entry.range.endByteOffset + 1) }));
  assert.deepEqual(rows(moved).map((row) => row.id), rows(SYMBOLS).map((row) => row.id));
});
