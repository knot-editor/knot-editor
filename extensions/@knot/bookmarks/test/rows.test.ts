import assert from "node:assert/strict";
import { test } from "node:test";
import type { Bookmark } from "../src/model.js";
import { bookmarkIds, childRows, pickerRows } from "../src/rows.js";

const mark = (id: string, uri: string, line: number, text = `line ${line}`, name?: string): Bookmark => ({
  id, uri, line, column: 0, text, ...(name === undefined ? {} : { name }),
});
const roots = ["file:///work"];
const list = [
  mark("b1", "file:///work/a.txt", 2, "  alpha  "),
  mark("b2", "file:///work/b.txt", 0),
  mark("b3", "file:///elsewhere/c.txt", 4, "", "A"),
];

test("only non-empty categories get a group, in category order", () => {
  const groups = childRows(list, "file:///work/a.txt", roots, null);
  assert.deepEqual(groups.map((row) => row.label), ["Current file", "Other files in workspace", "Other bookmarks"]);
  assert.ok(groups.every((row) => row.kind === "group"));
  assert.deepEqual(childRows(list, null, roots, null).map((row) => row.label), ["Other files in workspace", "Other bookmarks"]);
});

test("no bookmarks leaves a message", () => {
  assert.deepEqual(childRows([], null, roots, null).map((row) => row.label), ["No bookmarks"]);
});

test("the current file's lines sit directly under its group", () => {
  const rows = childRows(list, "file:///work/a.txt", roots, "group:current");
  assert.deepEqual(rows.map((row) => row.label), ["3 · alpha"]);
  assert.equal(rows[0]!.command, "bookmarks.open");
  assert.deepEqual(rows[0]!.arguments, { id: "b1" });
  assert.equal(rows[0]!.actions![0]!.command, "bookmarks.remove");
});

test("other categories group lines by file, and a name shows as the description", () => {
  const files = childRows(list, "file:///work/a.txt", roots, "group:other");
  assert.deepEqual(files.map((row) => row.label), ["c.txt"]);
  const lines = childRows(list, "file:///work/a.txt", roots, files[0]!.id);
  assert.deepEqual(lines.map((row) => [row.label, row.description]), [["5", "A"]]);
});

test("the selected rows name their bookmarks, groups and files none", () => {
  assert.deepEqual(bookmarkIds(["group:other", "file:other:file:///elsewhere/c.txt", "line:b3", "line:b1"]), ["b3", "b1"]);
});

test("a group's action removes all of its category", () => {
  const [group] = childRows(list, null, roots, null);
  assert.deepEqual(group!.actions![0]!.arguments, { category: "workspace" });
});

test("picker rows carry the text, file and line, and the mark's name in their category's section", () => {
  const rows = pickerRows(list, "file:///work/a.txt", roots);
  assert.deepEqual(rows.map((row) => [row.id, row.section, row.label, row.description, row.hint]), [
    ["b1", "current", "alpha", "a.txt:3", undefined],
    ["b2", "workspace", "line 0", "b.txt:1", undefined],
    ["b3", "other", "Line 5", "c.txt:5", "A"],
  ]);
  assert.deepEqual(rows[0]!.actions, ["remove"]);
});

test("only the Other bookmarks carry their owner's badge", () => {
  const badge = { text: "EL", color: "#123456" };
  const badges = new Map([["file:///elsewhere/c.txt", badge], ["file:///work/b.txt", { text: "WK", color: "#654321" }]]);
  const [file] = childRows(list, null, roots, "group:other", badges);
  assert.deepEqual(file!.pills, [badge]);
  assert.equal(childRows(list, null, roots, "group:workspace", badges)[0]!.pills, undefined);
  const rows = pickerRows(list, "file:///work/a.txt", roots, badges);
  assert.deepEqual(rows.map((row) => row.badge), [undefined, undefined, badge]);
  assert.equal(childRows(list, null, roots, "group:other")[0]!.pills, undefined);
  assert.equal(pickerRows(list, null, roots)[2]!.badge, undefined);
});
