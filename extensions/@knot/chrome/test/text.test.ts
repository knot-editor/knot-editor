import assert from "node:assert/strict";
import { test } from "node:test";
import { indentationText, languageText, positionOf, positionText, selectionSize } from "../src/text.js";

test("positions read as line, column, and the selection when there is one", () => {
  assert.equal(positionText(3, 5, null), "Ln 3, Col 5");
  assert.equal(positionText(3, 5, "12 selected"), "Ln 3, Col 5 (12 selected)");
});

test("small selections count characters and large ones kilobytes", () => {
  assert.equal(selectionSize({ text: "é😀a" } as never, 7), "3 selected");
  assert.equal(selectionSize(null, 3 * 1024 * 1024), "3072 KB selected");
});

test("indentation names the style and its size", () => {
  assert.equal(indentationText({ style: "spaces", indentSize: 4, tabSize: 4 }), "Spaces: 4");
  assert.equal(indentationText({ style: "tabs", indentSize: 8, tabSize: 8 }), "Tab Size: 8");
  assert.equal(indentationText({ style: "tabs", indentSize: 4, tabSize: 8 }), "Indent: 4, Tab: 8");
});

test("languages show their name, falling back to the ID", () => {
  const registered = [{ id: "rust", name: "Rust" }] as never;
  assert.equal(languageText("rust", registered), "Rust");
  assert.equal(languageText("zig", registered), "zig");
  assert.equal(languageText("plaintext", registered), "Plain Text");
});

/** An editor whose caret is on the second line, "\tsecond é", which starts at byte 4. */
const editorAt = (anchor: number, caret: number) =>
  ({ selection: async () => ({ anchor, caret, line: 1, lines: [{ line: 1, startByteOffset: 4, text: "\tsecond é" }] }) }) as never;
const buffer = { snapshot: async () => ({ text: "a\té" }) } as never;

test("the position counts characters and a tab as one, up to the caret of either direction", async () => {
  assert.equal(await positionOf(editorAt(14, 14), buffer), "Ln 2, Col 10");
  assert.equal(await positionOf(editorAt(0, 5), buffer), "Ln 2, Col 2 (3 selected)");
  assert.equal(await positionOf(editorAt(14, 4), buffer), "Ln 2, Col 1 (3 selected)");
});

test("an editor or document closed meanwhile has no position", async () => {
  for (const code of ["InvalidTarget", "BufferClosed"]) {
    const closed = { selection: async () => { throw Object.assign(new Error(code), { code }); } } as never;
    assert.equal(await positionOf(closed, buffer), null);
  }
});
