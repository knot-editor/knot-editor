import assert from "node:assert/strict";
import { test } from "node:test";
import { type MarkRow, renderMarks } from "../src/marks.js";

const row = (name: string, line: number, col: number, text: string, offset = 0): MarkRow => ({
  name, line, col, text, target: { uri: "file:///a.txt", offset },
});

const rows = [
  row("A", 4, 2, "/work/b.txt", 40),
  row("<", 0, 0, "one"),
  row("b", 9, 11, "text of b", 90),
  row("'", 1, 0, "two", 4),
  row("a", 0, 3, "one", 3),
];

test("marks are listed in Vim's order with its columns", () => {
  const rendered = renderMarks(rows, null);
  assert.ok(typeof rendered !== "string");
  assert.equal(
    rendered.text,
    [
      "mark line  col file/text",
      " '      2    0 two",
      " a      1    3 one",
      " b     10   11 text of b",
      " A      5    2 /work/b.txt",
      " <      1    0 one",
      "",
    ].join("\n"),
  );
});

test("each row jumps to its mark and the header does nothing", () => {
  const rendered = renderMarks(rows, null);
  assert.ok(typeof rendered !== "string");
  assert.equal(rendered.actions[0], null);
  assert.deepEqual((rendered.actions[1] as { arguments: unknown }).arguments, { uri: "file:///a.txt", offset: 4 });
  assert.equal(rendered.actions.length, 6);
});

test("names filter the listing and an empty match is E283", () => {
  const rendered = renderMarks(rows, "aA");
  assert.ok(typeof rendered !== "string");
  assert.deepEqual(rendered.text.trimEnd().split("\n").map((line) => line.slice(1, 2)), ["a", "a", "A"]);
  assert.equal(renderMarks(rows, "xy"), 'E283: No marks matching "xy"');
  assert.equal(renderMarks([], null), 'E283: No marks matching ""');
});

test("the header, names and numbers are colored over their bytes", () => {
  const rendered = renderMarks([row("a", 0, 3, "é")], null);
  assert.ok(typeof rendered !== "string");
  const spans = rendered.contributions.map(({ range, decoration }) => [
    range.startByteOffset, range.endByteOffset, (decoration as { color: string }).color,
  ]);
  const header = "mark line  col file/text\n".length;
  assert.deepEqual(spans, [
    [0, header - 1, "editor.generated.detail"],
    [header + 1, header + 2, "editor.generated.heading"],
    [header + 3, header + 14, "editor.generated.detail"],
  ]);
});
