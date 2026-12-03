import assert from "node:assert/strict";
import { test } from "node:test";
import type { DocumentId } from "knot";
import { answerFor, labelFor, MAX_LABEL, parseRowId, rowId } from "../src/rows.js";

const result = {
  files: [
    {
      uri: "file:///work/app/src/main.rs",
      document: null,
      directory: "file:///work/app",
      path: "src/main.rs",
      lines: [
        { line: 0, text: "fn main() {", ranges: [[3, 7]] as [number, number][] },
        { line: 4, text: "    main();", ranges: [[4, 8]] as [number, number][] },
      ],
    },
    {
      uri: "file:///work/app/README.md",
      document: null,
      directory: "file:///work/app",
      path: "README.md",
      lines: [{ line: 2, text: "Run main", ranges: [[4, 8]] as [number, number][] }],
    },
  ],
  more: false,
};

test("each file is a section headed by its path, with a row per line", () => {
  const answer = answerFor(result, false, "⌘↵");
  assert.deepEqual(answer.sections, [
    { id: "file:///work/app/src/main.rs", label: "src/main.rs" },
    { id: "file:///work/app/README.md", label: "README.md" },
  ]);
  assert.deepEqual(
    answer.rows.map((row) => [row.label, row.hint, row.section, row.labelMatches]),
    [
      ["fn main() {", "1", "file:///work/app/src/main.rs", [[3, 7]]],
      ["main();", "5", "file:///work/app/src/main.rs", [[0, 4]]],
      ["Run main", "3", "file:///work/app/README.md", [[4, 8]]],
    ],
  );
});

test("a row's ID names the file, line, and first match", () => {
  const [, second] = answerFor(result, false, "⌘↵").rows;
  assert.deepEqual(parseRowId(second!.id), { uri: "file:///work/app/src/main.rs", document: null, line: 4, start: 4, end: 8 });
  const match = { uri: "file:///a:b/c.rs", document: null, line: 10, start: 0, end: 2 };
  assert.deepEqual(parseRowId(rowId(match)), match);
  const document = { uri: null, document: "doc-1", line: 0, start: 1, end: 3 };
  assert.deepEqual(parseRowId(rowId(document)), document);
  assert.equal(parseRowId("more:"), null);
});

test("with several roots a header starts with its root's name", () => {
  assert.equal(answerFor(result, true, "⌘↵").sections?.[0]?.label, "app/src/main.rs");
});

test("the footer names the key that opens a tab and how many lines are listed", () => {
  assert.equal(answerFor(result, false, "⌘↵").footer, "⌘↵ Open results in a tab · 3 matching lines");
  const capped = answerFor({ ...result, more: true }, false, "⌘↵");
  assert.equal(capped.footer, "⌘↵ Open results in a tab · first 3 matching lines");
  assert.equal(capped.rows.length, 3);
});

test("a long line is cut, starting near a match far into it", () => {
  const text = `${"x".repeat(300)}match${"y".repeat(300)}`;
  const { label, matches } = labelFor(text, [[300, 305]]);
  assert.equal(label.length, MAX_LABEL + 1);
  assert.ok(label.startsWith("…"));
  assert.equal(label.slice(matches[0]![0], matches[0]![1]), "match");
  // A match past the cut is dropped.
  assert.deepEqual(labelFor(`${"a".repeat(MAX_LABEL)}b`, [[0, 1], [MAX_LABEL, MAX_LABEL + 1]]).matches, [[0, 1]]);
});

const untitled = (path: string, document: string) => ({
  uri: null,
  document: document as DocumentId,
  directory: null,
  path,
  lines: [{ line: 0, text: "andrea", ranges: [[0, 6]] as [number, number][] }],
});

test("documents without a file are sections headed in brackets, numbered from the second", () => {
  const answer = answerFor({ files: [untitled("Untitled", "d1"), untitled("Untitled", "d2"), result.files[0]!], more: false }, true, "⌘↵");
  assert.deepEqual(answer.sections?.map((section) => [section.id, section.label]), [
    ["d1", "[Untitled]"],
    ["d2", "[Untitled 2]"],
    ["file:///work/app/src/main.rs", "app/src/main.rs"],
  ]);
  assert.deepEqual(parseRowId(answer.rows[1]!.id), { uri: null, document: "d2", line: 0, start: 0, end: 6 });
});
