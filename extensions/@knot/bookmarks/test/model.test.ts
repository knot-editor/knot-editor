import assert from "node:assert/strict";
import { test } from "node:test";
import { categorize, clampColumn, clampLine, fromRecord, offsetInText, toRecord, deletesLine, inFile, neighbor, place, sameIdentity, type Bookmark, type Placement } from "../src/model.js";

const at = (uri: string, line: number, name?: string): Placement => ({
  uri, line, column: 0, text: `line ${line}`, ...(name === undefined ? {} : { name }),
});
const mark = (id: string, uri: string, line: number, name?: string): Bookmark => ({ id, ...at(uri, line, name) });

test("an unnamed bookmark is one per line of a file", () => {
  assert.ok(sameIdentity(at("file:///a", 3), at("file:///a", 3)));
  assert.ok(!sameIdentity(at("file:///a", 3), at("file:///a", 4)));
  assert.ok(!sameIdentity(at("file:///a", 3), at("file:///b", 3)));
  assert.ok(!sameIdentity(at("file:///a", 3), at("file:///a", 3, "a")));
});

test("a lowercase name is unique per file and an uppercase one across files", () => {
  assert.ok(sameIdentity(at("file:///a", 1, "a"), at("file:///a", 9, "a")));
  assert.ok(!sameIdentity(at("file:///a", 1, "a"), at("file:///b", 1, "a")));
  assert.ok(!sameIdentity(at("file:///a", 1, "a"), at("file:///a", 1, "b")));
  assert.ok(sameIdentity(at("file:///a", 1, "A"), at("file:///b", 7, "A")));
});

test("placing an existing identity moves it and keeps its ID", () => {
  const list = [mark("1", "file:///a", 1, "A"), mark("2", "file:///a", 5)];
  const moved = place(list, at("file:///b", 8, "A"), "3");
  assert.deepEqual(moved.map((bookmark) => [bookmark.id, bookmark.uri, bookmark.line]), [
    ["1", "file:///b", 8],
    ["2", "file:///a", 5],
  ]);
  const added = place(list, at("file:///a", 6), "3");
  assert.deepEqual(added.map((bookmark) => bookmark.id), ["1", "2", "3"]);
});

test("next and previous wrap around the file", () => {
  const list = inFile([mark("1", "file:///a", 9), mark("2", "file:///a", 2), mark("3", "file:///b", 4), mark("4", "file:///a", 5)], "file:///a");
  assert.deepEqual(list.map((bookmark) => bookmark.line), [2, 5, 9]);
  assert.equal(neighbor(list, 2, "next")?.line, 5);
  assert.equal(neighbor(list, 3, "next")?.line, 5);
  assert.equal(neighbor(list, 9, "next")?.line, 2);
  assert.equal(neighbor(list, 5, "previous")?.line, 2);
  assert.equal(neighbor(list, 2, "previous")?.line, 9);
  assert.equal(neighbor(list, 0, "previous")?.line, 9);
  assert.equal(neighbor([list[0]!], 2, "next")?.line, 2);
  assert.equal(neighbor([], 2, "next"), null);
});

test("bookmarks fall into the current file, the roots, and the rest", () => {
  const list = [
    mark("1", "file:///work/b.rs", 3),
    mark("2", "file:///work/a.rs", 9),
    mark("3", "file:///work/a.rs", 1),
    mark("4", "file:///elsewhere/c.rs", 2),
    mark("5", "file:///workshop/d.rs", 2),
  ];
  const result = categorize(list, "file:///work/a.rs", ["file:///work"]);
  assert.deepEqual(result.current.map((bookmark) => bookmark.id), ["3", "2"]);
  assert.deepEqual(result.workspace.map((bookmark) => bookmark.id), ["1"]);
  assert.deepEqual(result.other.map((bookmark) => bookmark.id), ["4", "5"]);
  assert.deepEqual(categorize(list, null, []).current, []);
});

test("an edit covering the whole line, break included, deletes it", () => {
  const edit = (startByteOffset: number, endByteOffset: number) => ({ range: { startByteOffset, endByteOffset } });
  const line = { start: 4, end: 8 };
  assert.ok(deletesLine([edit(4, 8)], line));
  assert.ok(deletesLine([edit(0, 20)], line));
  assert.ok(!deletesLine([edit(4, 7)], line), "the line break stays");
  assert.ok(!deletesLine([edit(5, 8)], line), "the line start stays");
  assert.ok(!deletesLine([edit(8, 12)], line));
  assert.ok(!deletesLine([edit(4, 4)], { start: 4, end: 4 }), "an empty last line has nothing to delete");
});

test("a line past the end clamps to the last line and a column past it to the start", () => {
  assert.equal(clampLine(9, 4), 3);
  assert.equal(clampLine(2, 4), 2);
  assert.equal(clampLine(0, 0), 0);
  assert.equal(clampColumn(3, 5), 3);
  assert.equal(clampColumn(6, 5), 0);
});

test("a record round-trips and skips invalid entries", () => {
  const list = [mark("1", "file:///a", 2, "a"), mark("2", "file:///b", 0)];
  const record = toRecord(list);
  assert.deepEqual(fromRecord(JSON.parse(JSON.stringify(record))), list.map(({ id: _id, ...placement }) => placement));
  const damaged = { schema: 1, bookmarks: [{ uri: "file:///a", line: -1, column: 0, text: "" }, { uri: 3 }, null, record.bookmarks[1]] };
  assert.deepEqual(fromRecord(damaged), [list[1] && { uri: "file:///b", line: 0, column: 0, text: "line 0" }]);
});

test("a record of another schema holds nothing", () => {
  assert.deepEqual(fromRecord({ schema: 2, bookmarks: [] }), []);
  assert.deepEqual(fromRecord(null), []);
  assert.deepEqual(fromRecord("text"), []);
});

test("an offset in text counts bytes and clamps like an open file", () => {
  const text = "ab\nçd\nef";
  assert.equal(offsetInText(text, 0, 1), 1);
  assert.equal(offsetInText(text, 1, 2), 5);
  assert.equal(offsetInText(text, 2, 1), 8);
  assert.equal(offsetInText(text, 2, 9), 7);
  assert.equal(offsetInText(text, 9, 0), 7);
});
