import assert from "node:assert/strict";
import { test } from "node:test";
import type { DocumentId } from "knot";
import { globs, relocate, render, stepIndex, summary, utf8Length } from "../src/results.js";

const ranges = (...pairs: [number, number][]) => pairs;

const result = {
  files: [
    {
      uri: "file:///work/app/src/main.rs",
      document: null,
      directory: "file:///work/app",
      path: "src/main.rs",
      lines: [
        { line: 0, text: "fn main() {", ranges: ranges([3, 7]) },
        { line: 11, text: "    let é = main;", ranges: ranges([12, 16]) },
      ],
    },
    {
      uri: "file:///work/app/README.md",
      document: null,
      directory: "file:///work/app",
      path: "README.md",
      lines: [{ line: 2, text: "main main", ranges: ranges([0, 4], [5, 9]) }],
    },
  ],
  more: false,
};

/** The text each contribution of `rendered` covers, with its style, `bold`
 * for bold text. */
function covered(rendered: ReturnType<typeof render>) {
  const bytes = Buffer.from(rendered.text);
  return rendered.contributions.map(({ range, decoration }) => [
    bytes.subarray(range.startByteOffset, range.endByteOffset).toString(),
    decoration?.fontWeight === 700 ? "bold" : decoration?.style,
  ]);
}

test("a header per file, its lines numbered and aligned within it, and a blank line between files", () => {
  const rendered = render(result, false);
  assert.equal(rendered.text, "src/main.rs\n   1: fn main() {\n  12: let é = main;\n\nREADME.md\n  3: main main\n");
  assert.deepEqual(covered(rendered), [
    ["src/main.rs", "bold"],
    ["   1:", "text"],
    ["main", "background"],
    ["  12:", "text"],
    ["main", "background"],
    ["README.md", "bold"],
    ["  3:", "text"],
    ["main", "background"],
    ["main", "background"],
  ]);
  assert.deepEqual([rendered.count, rendered.files, summary(rendered)], [4, 2, "4 matches in 2 files"]);
});

test("each line opens a match, the header its file's first, and the blank line none", () => {
  const rendered = render(result, false);
  const opened = rendered.actions.map((action) =>
    action === null || typeof action === "string" ? action : [(action.arguments as { line: number }).line, action.name]);
  assert.deepEqual(opened, [[0, "search.open-result"], [0, "search.open-result"], [11, "search.open-result"], null, [2, "search.open-result"], [2, "search.open-result"]]);
  assert.deepEqual(rendered.matches.map(({ line, match }) => [line, match.line, match.text]), [
    [1, 0, "fn main() {"],
    [2, 11, "    let é = main;"],
    [5, 2, "main main"],
  ]);
  // A match line's range is its first match, past the two-byte "é".
  const second = rendered.matches[1]!.range;
  assert.equal(Buffer.from(rendered.text).subarray(second.startByteOffset, second.endByteOffset).toString(), "main");
});

test("with several roots a header starts with its root's name, and a capped search says so", () => {
  const rendered = render({ ...result, more: true }, true);
  assert.ok(rendered.text.startsWith("app/src/main.rs\n"));
  assert.equal(summary(rendered), "First 4 matches in 2 files");
  assert.equal(summary(render({ files: [], more: false }, false)), "No matches");
  assert.equal(render({ files: [], more: false }, false).text, "");
});

test("UTF-8 lengths count surrogate pairs as four bytes", () => {
  assert.equal(utf8Length("aé€😀"), 1 + 2 + 3 + 4);
  assert.equal(utf8Length("aé€😀", 2), 3);
});

test("a match is found again on its line, the nearest line reading the same, or holding its text", () => {
  const match = { uri: "u", document: null, line: 2, start: 4, end: 8, text: "let main = 1;" };
  assert.deepEqual(relocate(["a", "b", "let main = 1;"], match), { line: 2, start: 4, end: 8 });
  assert.deepEqual(relocate(["let main = 1;", "x", "y", "let main = 1;"], match), { line: 3, start: 4, end: 8 });
  assert.deepEqual(relocate(["x", "call(main);"], match), { line: 1, start: 5, end: 9 });
  // Gone altogether: the line as it was, clamped to the file.
  assert.deepEqual(relocate(["x", "abcdef"], match), { line: 1, start: 4, end: 4 });
});

test("the files field is comma-separated globs, an exclude starting with !", () => {
  assert.deepEqual(globs(" *.rs, !target ,, src/** ,!"), { include: ["*.rs", "src/**"], exclude: ["target"] });
  assert.deepEqual(globs(""), { include: [], exclude: [] });
});

test("a document without a file is headed in brackets, colored apart, and opens by its identity", () => {
  const untitled = (document: string) => ({
    uri: null,
    document: document as DocumentId,
    directory: null,
    path: "Untitled",
    lines: [{ line: 0, text: "andrea", ranges: ranges([0, 6]) }],
  });
  const rendered = render({ files: [untitled("d1"), untitled("d2")], more: false }, false);
  assert.equal(rendered.text, "[Untitled]\n  1: andrea\n\n[Untitled 2]\n  1: andrea\n");
  assert.deepEqual(rendered.contributions.filter(({ decoration }) => decoration?.fontWeight === 700).map(({ decoration }) => decoration?.color), [
    "search.untitled",
    "search.untitled",
  ]);
  assert.deepEqual(
    rendered.matches.map(({ match }) => [match.uri, match.document]),
    [[null, "d1"], [null, "d2"]],
  );
});

test("stepping goes to the match after or before the caret's line, wrapping", () => {
  const matches = [{ line: 1 }, { line: 4 }, { line: 6 }];
  assert.deepEqual([0, 1, 4, 6].map((line) => stepIndex(matches, line, true)), [0, 1, 2, 0]);
  assert.deepEqual([0, 1, 4, 7].map((line) => stepIndex(matches, line, false)), [2, 2, 0, 2]);
});
