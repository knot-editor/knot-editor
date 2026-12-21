import assert from "node:assert/strict";
import { test } from "node:test";
import type { TextObject } from "../src/keys.js";
import { linesOf } from "../src/motions.js";
import { type Span, type Syntax, type SyntaxMatch, textObject } from "../src/objects.js";

/** The text a text object covers in `text`, where "‸" marks the caret, or
 * the covered lines joined with "\n" plus "(lines)" when linewise. */
async function covered(text: string, object: TextObject, around: boolean, count = 1): Promise<string | null> {
  const before = text.split("\n");
  const line = before.findIndex((candidate) => candidate.includes("‸"));
  const col = before[line]!.indexOf("‸");
  const plain = text.replace("‸", "");
  const lines = linesOf(plain);
  const region = await textObject(lines, { line, col }, object, around, count);
  if (region === null) return null;
  const rows = plain.split("\n");
  if (region.linewise) return `${rows.slice(region.start.line, region.end.line + 1).join("\n")} (lines)`;
  const offset = ({ line: row, col: column }: { line: number; col: number }) =>
    rows.slice(0, row).reduce((sum, candidate) => sum + candidate.length + 1, 0) + column;
  return plain.slice(offset(region.start), offset(region.end));
}

test("iw and aw take words, white space, and the white space around them", async () => {
  assert.equal(await covered("foo b‸ar baz", "word", false), "bar");
  assert.equal(await covered("foo b‸ar baz", "word", true), "bar ");
  assert.equal(await covered("foo b‸ar", "word", true), " bar", "no white space after takes it before");
  assert.equal(await covered("  b‸ar", "word", true), "bar", "indentation stays");
  assert.equal(await covered("a‸  b c", "word", false), "  ");
  assert.equal(await covered("a‸  b c", "word", true), "  b");
  assert.equal(await covered("‸a b c", "word", false, 3), "a b");
  assert.equal(await covered("‸a b c", "word", true, 2), "a b ");
  assert.equal(await covered("‸foo.bar", "word", false), "foo");
  assert.equal(await covered("‸foo.bar x", "WORD", false), "foo.bar");
  assert.equal(await covered("‸", "word", false), null);
});

test("bracket objects find the enclosing pair by counting", async () => {
  assert.equal(await covered("f(a, ‸b)", "paren", false), "a, b");
  assert.equal(await covered("f(a, ‸b)", "paren", true), "(a, b)");
  assert.equal(await covered("f‸(a)", "paren", false), "a", "on the opener");
  assert.equal(await covered("f(a‸)", "paren", false), "a", "on the closer");
  assert.equal(await covered("(a (‸b) c)", "paren", false, 2), "a (b) c");
  assert.equal(await covered("(a (b) ‸c)", "paren", false), "a (b) c", "a nested pair before is skipped");
  assert.equal(await covered("‸a (b)", "paren", false), null);
  assert.equal(await covered("f(‸)", "paren", false), "");
  assert.equal(await covered("[<‸a>]", "angle", false), "a");
  assert.equal(await covered("[<‸a>]", "bracket", true), "[<a>]");
});

test("i{ over a block leaves out the opener's line end and the closer's indentation", async () => {
  // The region ends at the closer line's start; operators then take whole
  // lines by Vim's rule for characterwise text ending at a line's start.
  assert.equal(await covered("f {\n    a‸;\n    b;\n}", "brace", false), "    a;\n    b;\n");
  assert.equal(await covered("f {\n    a‸;\n  }", "brace", false), "    a;\n");
  assert.equal(await covered("f {\n  a‸, b }", "brace", false), "  a, b ");
});

test("quote objects pair quotes from the line's start when on one", async () => {
  assert.equal(await covered('x = "a‸b";', "dquote", false), "ab");
  assert.equal(await covered('x = ‸"ab";', "dquote", false), "ab");
  assert.equal(await covered('x = "ab‸";', "dquote", false), "ab");
  assert.equal(await covered('x "a‸b" y', "dquote", true), '"ab" ');
  assert.equal(await covered('x "a‸b"', "dquote", true), ' "ab"');
  assert.equal(await covered('‸x "ab"', "dquote", false), "ab", "the next quoted text");
  assert.equal(await covered('"a\\"‸b"', "dquote", false), 'a\\"b', "escaped quotes are skipped");
  assert.equal(await covered("'‸a'", "squote", false), "a");
  assert.equal(await covered("`‸a`", "backtick", false), "a");
  assert.equal(await covered('‸x "ab', "dquote", false), null);
});

test("ip and ap take runs of lines", async () => {
  const text = "a\n‸b\n\n\nc\nd";
  assert.equal(await covered(text, "paragraph", false), "a\nb (lines)");
  assert.equal(await covered(text, "paragraph", true), "a\nb\n\n (lines)");
  assert.equal(await covered(text, "paragraph", false, 2), "a\nb\n\n (lines)");
  assert.equal(await covered("a\n\n‸ \nb", "paragraph", false), "\n  (lines)", "white space counts as blank");
  assert.equal(await covered("a\n\n‸\nb", "paragraph", true), "\n\nb (lines)", "blank lines take the paragraph after");
  assert.equal(await covered("a\n\n‸b", "paragraph", true), "\nb (lines)", "the last paragraph takes the blank lines before");
});

test("is and as take sentences and the white space around them", async () => {
  const text = "One. T‸wo here.  Three.";
  assert.equal(await covered(text, "sentence", false), "Two here.");
  assert.equal(await covered(text, "sentence", true), "Two here.  ");
  assert.equal(await covered(text, "sentence", false, 2), "Two here.  ");
  assert.equal(await covered(text, "sentence", true, 2), " Two here.  Three.", "the last one has no white space after");
  assert.equal(await covered("One. Two‸.  Three.", "sentence", false), "Two.", "the closing period belongs to its sentence");
  assert.equal(await covered("One. Two.  ‸ Three.", "sentence", false), "   ", "white space is a unit of its own");
  assert.equal(await covered("One. Two.  ‸ Three.", "sentence", true), "   Three.", "as on white space takes the next sentence");
  assert.equal(await covered("One. T‸wo.", "sentence", true), " Two.", "the last sentence takes the white space before");
  assert.equal(await covered('Say "hi." ‸Then (go.) Go', "sentence", false), "Then (go.)");
});

test("a sentence spans lines and stops at empty lines", async () => {
  assert.equal(await covered("A b\n‸c d. E.\n\nF.", "sentence", false), "A b\nc d.");
  assert.equal(await covered("A.\n\n‸F.", "sentence", true), "F.", "no sentence before in the paragraph");
  assert.equal(await covered("A.\n‸\nF.", "sentence", false), null);
});

/** A syntax over `text` whose functions are the given offsets: `[outer, inner]` pairs. */
function functions(text: string, ranges: readonly (readonly [[number, number], [number, number] | null])[]): Syntax {
  const rows = text.split("\n");
  const position = (offset: number) => {
    let line = 0;
    let rest = offset;
    while (rest > rows[line]!.length) rest -= rows[line++]!.length + 1;
    return { line, col: rest };
  };
  const offsetOf = ({ line, col }: { line: number; col: number }) =>
    rows.slice(0, line).reduce((sum, row) => sum + row.length + 1, 0) + col;
  const span = ([start, end]: [number, number]): Span => ({ start: position(start), end: position(end) });
  const matches: SyntaxMatch[] = ranges.map(([outer, inner]) => ({ outer: span(outer), inner: inner && span(inner) }));
  return {
    async enclosing(at, object) {
      if (object !== "function") return null;
      const caret = offsetOf(at);
      return ranges.flatMap(([outer], index) => outer[0] <= caret && caret < outer[1] ? [matches[index]!] : [])
        .sort((a, b) => offsetOf(b.outer.start) - offsetOf(a.outer.start));
    },
    async nextStart(at) {
      const caret = offsetOf(at);
      const next = ranges.map(([outer]) => outer[0]).filter((start) => start > caret).sort((a, b) => a - b)[0];
      return next === undefined ? null : position(next);
    },
  };
}

test("tree objects take the count-th enclosing match, or the next one on the line", async () => {
  // fn a() { fn b() { x } }  with b's contents "x".
  const text = "fn a() { fn b() { x } }";
  const syntax = functions(text, [[[0, 23], [9, 21]], [[9, 21], [18, 19]]]);
  const at = { line: 0, col: 18 };
  const rows = async (count: number, around: boolean) => {
    const region = await textObject(linesOf(text), at, "function", around, count, syntax);
    return region === null ? null : text.slice(region.start.col, region.end.col);
  };
  assert.equal(await rows(1, true), "fn b() { x }");
  assert.equal(await rows(1, false), "x");
  assert.equal(await rows(2, false), "fn b() { x }");
  assert.equal(await rows(3, true), null);
  const before = await textObject(linesOf("  fn b() { x }"), { line: 0, col: 0 }, "function", true, 1,
    functions("  fn b() { x }", [[[2, 14], [11, 12]]]));
  assert.deepEqual(before?.start, { line: 0, col: 2 }, "the next match on the line");
  assert.equal(await textObject(linesOf(text), at, "class", true, 1, syntax), null, "an object no language defines");
  assert.equal(await textObject(linesOf(text), at, "function", true, 1, null), null, "no syntax");
});

test("a tree object without contents has no inner range", async () => {
  const syntax = functions("fn f() {}", [[[0, 9], null]]);
  assert.equal(await textObject(linesOf("fn f() {}"), { line: 0, col: 1 }, "function", false, 1, syntax), null);
  assert.notEqual(await textObject(linesOf("fn f() {}"), { line: 0, col: 1 }, "function", true, 1, syntax), null);
});

test("tag objects scan the text for the enclosing element", async () => {
  assert.equal(await covered("<a><b>x‸y</b> z</a>", "tag", false), "xy");
  assert.equal(await covered("<a><b>x‸y</b> z</a>", "tag", true), "<b>xy</b>");
  assert.equal(await covered("<a><b>x‸y</b> z</a>", "tag", false, 2), "<b>xy</b> z");
  assert.equal(await covered("<a><br/>x‸</a>", "tag", false), "<br/>x");
  assert.equal(await covered("<a><b>x‸y</a>", "tag", false), "<b>xy", "an unclosed tag is skipped");
  assert.equal(await covered("‸t <i>u</i>", "tag", true), "<i>u</i>", "the next element on the line");
  assert.equal(await covered("<a>‸</a>", "tag", false), null, "no contents");
  assert.equal(await covered("<a>\n‸x\n</a>", "tag", true), "<a>\nx\n</a>");
  assert.equal(await covered("‸x", "tag", true), null);
});
