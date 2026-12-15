import assert from "node:assert/strict";
import { afterEach, beforeEach, mock, test } from "node:test";
import type { DocumentId, DocumentSymbol, SymbolKind, TreeItem, WindowTarget } from "knot";
import { workbench } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { GO_TO_SYMBOL, VIEW_ID } from "../src/rows.js";

// Package tests get Node's own timers, which mock.timers drives. Its mocked
// timeouts ignore refresh(), so debouncing is covered by the product tests.
beforeEach(() => {
  host.reset();
  mock.timers.enable({ apis: ["setTimeout"] });
});
afterEach(() => mock.timers.reset());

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

const settle = async () => {
  for (let turn = 0; turn < 6; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

async function rest(milliseconds = 200) {
  mock.timers.tick(milliseconds);
  await settle();
}

async function setup(symbols: readonly DocumentSymbol[] | null = SYMBOLS) {
  const document = host.addDocument({ text: TEXT, uri: "file:///work/shape.rs" });
  if (symbols !== null) host.setSymbols(document, symbols);
  const window = host.openWindow({ documents: [document] });
  await start();
  await settle();
  return { document, window };
}

const children = (window: WindowTarget, parent: string | null = null): Promise<TreeItem[]> =>
  host.treeItems(VIEW_ID, window, parent);

test("the symbols of the active editor are a tree of their kinds' icons", async () => {
  const { window } = await setup();
  const rows = await children(window);
  assert.deepEqual(rows.map((row) => [row.label, row.icon, row.collapsibleState]), [
    ["Shape", "symbol.struct", "none"],
    ["Shape", "symbol.implementation", "expanded"],
    ["main", "symbol.function", "none"],
  ]);
  assert.notEqual(rows[0]!.id, rows[1]!.id);
  assert.deepEqual((await children(window, rows[1]!.id)).map((row) => [row.label, row.icon]), [
    ["area", "symbol.method"],
    ["name", "symbol.method"],
  ]);
  assert.equal(rows[2]!.command, GO_TO_SYMBOL);
});

test("a window without an editor, or an editor without symbols, shows a message", async () => {
  const { window } = await setup(null);
  assert.deepEqual((await children(window)).map((row) => row.label), ["No symbols"]);
  assert.deepEqual((await children(host.openWindow())).map((row) => row.label), ["No editor"]);
});

test("activating a row puts the caret at its symbol, and Enter focuses the editor", async () => {
  const { window } = await setup();
  const [, impl] = await children(window);
  const [, name] = await children(window, impl!.id);
  const editor = await workbench.editor(host.viewTarget(window, 0));
  await host.run(GO_TO_SYMBOL, { window, view: VIEW_ID, arguments: { gesture: "click", arguments: name!.arguments ?? null } });
  assert.equal((await editor.selection()).caret, at("name"));
  assert.equal(host.editorReveal(window), "center");
  assert.equal(host.editorJumped(window), true);
  assert.equal(host.editorFocusCount(window), 0);
  await host.run(GO_TO_SYMBOL, { window, view: VIEW_ID, arguments: { gesture: "enter", arguments: { offset: 0 } } });
  assert.equal((await editor.selection()).caret, 0);
  assert.equal(host.editorFocusCount(window), 1);
  await host.run(GO_TO_SYMBOL, { window, view: VIEW_ID, arguments: { gesture: "doubleClick", arguments: { offset: 0 } } });
  assert.equal(host.editorFocusCount(window), 2);
});

test("the tree selects the innermost symbol around the caret once it rests", async () => {
  const { window } = await setup();
  const view = host.view(VIEW_ID);
  const [, impl] = await children(window);
  const [area] = await children(window, impl!.id);
  const editor = await workbench.editor(host.viewTarget(window, 0));
  await editor.setSelection({ anchor: at("area"), caret: at("area") });
  await rest(199);
  assert.deepEqual(view.reveals.slice(1), []);
  await rest(1);
  assert.deepEqual(view.reveals.at(-1), [impl!.id, area!.id]);
  await editor.setSelection({ anchor: at("main"), caret: at("main") });
  await rest();
  const [, , main] = await children(window);
  assert.deepEqual(view.reveals.at(-1), [main!.id]);
});

test("a row keeps its ID when the text before it changes", async () => {
  const { window, document } = await setup();
  const before = (await children(window)).map((row) => row.id);
  host.setSymbols(document, SYMBOLS.map((entry) => ({ ...entry, range: range(entry.range.startByteOffset + 1, entry.range.endByteOffset + 1) })));
  await rest();
  assert.deepEqual((await children(window)).map((row) => row.id), before);
});

test("the tree loads again after symbols change, once changes rest", async () => {
  const { window, document } = await setup();
  const view = host.view(VIEW_ID);
  const loaded = view.invalidated.length;
  host.setSymbols(document, SYMBOLS.slice(0, 1));
  await rest(199);
  assert.equal(view.invalidated.length, loaded);
  await rest(1);
  assert.deepEqual(view.invalidated.slice(loaded), [{ parent: null, window }]);
  assert.deepEqual((await children(window)).map((row) => row.label), ["Shape"]);
});

test("a window that closes stops following", async () => {
  const { window, document } = await setup();
  const view = host.view(VIEW_ID);
  const loaded = view.invalidated.length;
  await host.emit({ type: "windowClosed", window } as never);
  host.setSymbols(document as DocumentId, []);
  await rest();
  assert.equal(view.invalidated.length, loaded);
});
