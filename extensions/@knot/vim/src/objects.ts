// Vim's text objects over lines of text, without host calls.
import type { TextObject } from "./keys.js";
import { classAt, type Lines, type Position, scanBracket, sentenceBlock } from "./motions.js";
import { firstNonBlank, nextColumn, previousColumn } from "./text.js";

/** Text an operator applies to. A characterwise region runs from `start` up
 * to `end`, exclusive; a linewise one covers the lines from `start.line`
 * through `end.line`. */
export type Region = Readonly<{ start: Position; end: Position; linewise: boolean }>;

/** A range of the text, as the positions it starts at and ends before. */
export type Span = Readonly<{ start: Position; end: Position }>;

/** One object the syntax tree finds: its whole `outer` range, and the
 * `inner` one that leaves out its delimiters, absent for an object without
 * contents. */
export type SyntaxMatch = Readonly<{ inner: Span | null; outer: Span }>;

/** The tree objects. */
export type TreeObject = "function" | "class" | "parameter" | "tag";

/** What the syntax tree tells of objects, for the document the lines are of. */
export interface Syntax {
  /** The matches of `object` around `at`, innermost first, or null where no
   * language of the text defines the object. */
  enclosing(at: Position, object: TreeObject): Promise<readonly SyntaxMatch[] | null>;
  /** Where the next match of `object` starts after `at`. */
  nextStart(at: Position, object: TreeObject): Promise<Position | null>;
}

const TREE_OBJECTS: ReadonlySet<TextObject> = new Set<TextObject>(["function", "class", "parameter", "tag"]);

/** Whether `object` comes from the syntax tree. */
export function isTreeObject(object: TextObject): object is TreeObject {
  return TREE_OBJECTS.has(object);
}

const PAIRS: Readonly<Partial<Record<TextObject, readonly [string, string]>>> = {
  paren: ["(", ")"], brace: ["{", "}"], bracket: ["[", "]"], angle: ["<", ">"],
};

const QUOTES: Readonly<Partial<Record<TextObject, string>>> = { dquote: '"', squote: "'", backtick: "`" };

/** The region of a text object at `at`, or null where there is none. */
export async function textObject(
  lines: Lines,
  at: Position,
  object: TextObject,
  around: boolean,
  count: number,
  syntax: Syntax | null = null,
): Promise<Region | null> {
  if (isTreeObject(object)) return treeObject(lines, syntax, at, object, around, count);
  if (object === "word" || object === "WORD") {
    return wordObject(await lines.text(at.line), at, count, object === "WORD", around);
  }
  if (object === "paragraph") return paragraphObject(lines, at.line, count, around);
  if (object === "sentence") return sentenceObject(lines, at, count, around);
  const pair = PAIRS[object];
  if (pair !== undefined) return bracketObject(lines, at, pair, count, around);
  return quoteObject(await lines.text(at.line), at, QUOTES[object]!, around);
}

/** `if`, `ic`, `ia` and their `a` forms: the count-th match around the caret
 * counting outward, or where none encloses it, the next match that starts on
 * the caret's line. `i` takes the match's contents, and fails on one without. */
async function treeObject(
  lines: Lines,
  syntax: Syntax | null,
  at: Position,
  object: TreeObject,
  around: boolean,
  count: number,
): Promise<Region | null> {
  if (syntax === null) return object === "tag" ? tagObject(lines, at, around, count) : null;
  let chain = await syntax.enclosing(at, object);
  if (chain === null) return object === "tag" ? tagObject(lines, at, around, count) : null;
  if (chain.length === 0) {
    const next = await syntax.nextStart(at, object);
    if (next === null || next.line !== at.line) return null;
    chain = (await syntax.enclosing(next, object)) ?? [];
  }
  const found = chain[count - 1];
  const span = found === undefined ? null : around ? found.outer : found.inner;
  return span === null ? null : { ...span, linewise: false };
}

/** One element found by scanning the text, as offsets into it. */
type TagPair = Readonly<{ open: number; innerStart: number; innerEnd: number; close: number }>;

const TAG = /<(\/?)([A-Za-z][^\s/>]*)[^>]*?(\/?)>/g;

/** The elements of `text` that have both tags, outermost first, found by
 * pairing each end tag with the nearest open tag of the same name. */
function tagPairs(text: string): TagPair[] {
  const open: { name: string; start: number; end: number }[] = [];
  const pairs: TagPair[] = [];
  for (const tag of text.matchAll(TAG)) {
    const start = tag.index!;
    const end = start + tag[0].length;
    if (tag[3] === "/") continue;
    if (tag[1] === "") {
      open.push({ name: tag[2]!, start, end });
      continue;
    }
    let index = open.length - 1;
    while (index >= 0 && open[index]!.name !== tag[2]) index--;
    if (index === -1) continue;
    const opener = open[index]!;
    open.length = index;
    pairs.push({ open: opener.start, innerStart: opener.end, innerEnd: start, close: end });
  }
  return pairs.sort((a, b) => a.open - b.open);
}

/** `it` and `at` in text without a tag query: the count-th element around the
 * caret, or the first one that starts after it on its line, found by
 * matching tags in the text. `i` fails on an empty element. */
async function tagObject(lines: Lines, at: Position, around: boolean, count: number): Promise<Region | null> {
  const rows: string[] = [];
  for (let line = 0, total = await lines.count(); line < total; line++) rows.push(await lines.text(line));
  const starts: number[] = [];
  let length = 0;
  for (const row of rows) {
    starts.push(length);
    length += row.length + 1;
  }
  const position = (offset: number): Position => {
    let line = starts.length - 1;
    while (starts[line]! > offset) line--;
    return { line, col: offset - starts[line]! };
  };
  const pairs = tagPairs(rows.join("\n"));
  const caret = starts[at.line]! + at.col;
  const enclosing = (offset: number) => pairs.filter((pair) => pair.open <= offset && offset < pair.close).reverse();
  let chain = enclosing(caret);
  if (chain.length === 0) {
    const next = pairs.find((pair) => pair.open > caret && pair.open < starts[at.line]! + rows[at.line]!.length);
    if (next === undefined) return null;
    chain = enclosing(next.open);
  }
  const found = chain[count - 1];
  if (found === undefined) return null;
  const [from, to] = around ? [found.open, found.close] : [found.innerStart, found.innerEnd];
  if (!around && from === to) return null;
  return { start: position(from), end: position(to), linewise: false };
}

/** The end of the run of one character class that starts at or spans `col`. */
function runEnd(text: string, col: number, big: boolean): number {
  const kind = classAt(text, col, big);
  let end = col;
  while (end < text.length && classAt(text, end, big) === kind) end = nextColumn(text, end);
  return end;
}

function runStart(text: string, col: number, big: boolean): number {
  const kind = classAt(text, col, big);
  let start = col;
  while (start > 0) {
    const before = previousColumn(text, start);
    if (classAt(text, before, big) !== kind) break;
    start = before;
  }
  return start;
}

/** `iw` and `aw`, and `iW` and `aW`, within the caret's line. `iw` takes
 * count runs of words or white space; `aw` takes count words with the white
 * space after each, or before the first when none follows the last, unless
 * that is the line's indentation. */
function wordObject(text: string, at: Position, count: number, big: boolean, around: boolean): Region | null {
  if (text.length === 0) return null;
  const line = at.line;
  let start = runStart(text, at.col, big);
  let end = runEnd(text, at.col, big);
  if (!around) {
    for (let n = 1; n < count && end < text.length; n++) end = runEnd(text, end, big);
  } else if (classAt(text, at.col, big) === 0) {
    for (let n = 0; n < count && end < text.length; n++) {
      end = runEnd(text, end, big);
      if (n < count - 1 && end < text.length) end = runEnd(text, end, big);
    }
  } else {
    let trailing = false;
    for (let n = 0; n < count; n++) {
      if (n > 0 && end < text.length) end = runEnd(text, end, big);
      trailing = end < text.length && classAt(text, end, big) === 0;
      if (trailing) end = runEnd(text, end, big);
    }
    if (!trailing && start > 0) {
      const white = runStart(text, previousColumn(text, start), big);
      if (white > 0) start = white;
    }
  }
  return { start: { line, col: start }, end: { line, col: end }, linewise: false };
}

/** `ip` and `ap`: count runs of non-blank or blank lines, where `ap` adds
 * the blank lines after each paragraph, or before it when none follow, or
 * starting on blank lines, the paragraph after them. */
async function paragraphObject(lines: Lines, line: number, count: number, around: boolean): Promise<Region> {
  const total = await lines.count();
  const blank = async (index: number) => /^[ \t]*$/.test(await lines.text(index));
  const runAfter = async (from: number) => {
    const kind = await blank(from);
    let end = from;
    while (end + 1 < total && (await blank(end + 1)) === kind) end++;
    return end;
  };
  const startsBlank = await blank(line);
  let start = line;
  while (start > 0 && (await blank(start - 1)) === startsBlank) start--;
  let end = await runAfter(line);
  const runs = around ? count * 2 : count;
  for (let n = 1; n < runs && end + 1 < total; n++) end = await runAfter(end + 1);
  if (around && !startsBlank && !(await blank(end)) && start > 0) {
    // No blank lines follow, so the ones before the paragraph go with it.
    start -= 1;
    while (start > 0 && (await blank(start - 1))) start--;
  }
  return { start: { line: start, col: 0 }, end: { line: end, col: 0 }, linewise: true };
}

/** `is` and `as`, within the caret's paragraph. `is` takes count sentences
 * or runs of white space between them; `as` takes count sentences with the
 * white space after each, or before the first when none follows the last. On
 * white space, `as` takes it with the sentences after it. */
async function sentenceObject(lines: Lines, at: Position, count: number, around: boolean): Promise<Region | null> {
  const block = await sentenceBlock(lines, at.line);
  const sentences = block.sentences;
  if (sentences.length === 0) return null;
  const caret = block.offset(at);
  const region = (start: number, end: number): Region => ({
    start: block.position(start), end: block.position(end), linewise: false,
  });
  const index = Math.max(0, sentences.filter((sentence) => sentence.start <= caret).length - 1);
  const current = sentences[index]!;
  const onWhite = caret >= current.end && current.end < current.next;
  const last = sentences.length - 1;
  if (!around) {
    const units = sentences.flatMap((sentence) => sentence.end < sentence.next
      ? [{ start: sentence.start, stop: sentence.end }, { start: sentence.end, stop: sentence.next }]
      : [{ start: sentence.start, stop: sentence.end }]);
    const unit = units.findIndex((candidate) => caret >= candidate.start && caret < candidate.stop);
    const from = Math.max(0, unit);
    return region(units[from]!.start, units[Math.min(from + count - 1, units.length - 1)]!.stop);
  }
  if (onWhite) {
    const end = index === last ? current.next : sentences[Math.min(index + count, last)]!.end;
    return region(current.end, end);
  }
  const final = sentences[Math.min(index + count - 1, last)]!;
  let start = current.start;
  if (final.end === final.next && index > 0) start = sentences[index - 1]!.end;
  return region(start, final.next);
}

/** `i(` and `a(` and the other pairs: the count-th pair around the caret,
 * matched by counting brackets in the text. `i(` leaves out an opener that
 * ends its line and the indentation before a closer on its own line, so an
 * operator on a block's lines takes them whole. */
async function bracketObject(
  lines: Lines,
  at: Position,
  [open, close]: readonly [string, string],
  count: number,
  around: boolean,
): Promise<Region | null> {
  const under = (await lines.text(at.line))[at.col];
  // A closer under the caret is skipped by the backward scan, which finds
  // its own opener.
  let opener = under === open ? at : await scanBracket(lines, at, close, open, false);
  for (let n = 1; n < count && opener !== null; n++) opener = await scanBracket(lines, opener, close, open, false);
  if (opener === null) return null;
  const closer = await scanBracket(lines, opener, open, close, true);
  if (closer === null) return null;
  if (around) {
    return { start: opener, end: { line: closer.line, col: closer.col + 1 }, linewise: false };
  }
  let start: Position = { line: opener.line, col: opener.col + 1 };
  if (start.col >= (await lines.text(opener.line)).length && opener.line < closer.line) {
    start = { line: opener.line + 1, col: 0 };
  }
  const closerText = await lines.text(closer.line);
  let end: Position = closer.col <= firstNonBlank(closerText) && closer.line > opener.line
    ? { line: closer.line, col: 0 }
    : closer;
  if (end.line < start.line || (end.line === start.line && end.col < start.col)) end = start;
  return { start, end, linewise: false };
}

/** The columns of the line's quote characters, skipping escaped ones. */
function quoteColumns(text: string, quote: string): number[] {
  const columns: number[] = [];
  for (let index = 0; index < text.length; index++) {
    if (text[index] === "\\") index++;
    else if (text[index] === quote) columns.push(index);
  }
  return columns;
}

/** `i"` and `a"` and the other quotes, within the caret's line. On a quote,
 * counting quotes from the line's start tells an opening one from a
 * closing one; elsewhere the quotes nearest the caret are used, or the next
 * quoted text after it. `a"` adds the white space after the closing quote,
 * or before the opening one when none follows. */
function quoteObject(text: string, at: Position, quote: string, around: boolean): Region | null {
  const quotes = quoteColumns(text, quote);
  let open: number | undefined;
  let close: number | undefined;
  const on = quotes.indexOf(at.col);
  if (on !== -1) {
    [open, close] = on % 2 === 0 ? [quotes[on], quotes[on + 1]] : [quotes[on - 1], quotes[on]];
  } else {
    const before = quotes.filter((column) => column < at.col).pop();
    open = before ?? quotes.find((column) => column > at.col);
    close = open === undefined ? undefined : quotes.find((column) => column > open!);
  }
  if (open === undefined || close === undefined) return null;
  const line = at.line;
  if (!around) return { start: { line, col: open + 1 }, end: { line, col: close }, linewise: false };
  let start = open;
  let end = close + 1;
  if (end < text.length && /[ \t]/.test(text[end]!)) {
    while (end < text.length && /[ \t]/.test(text[end]!)) end++;
  } else {
    while (start > 0 && /[ \t]/.test(text[start - 1]!)) start--;
  }
  return { start: { line, col: start }, end: { line, col: end }, linewise: false };
}
