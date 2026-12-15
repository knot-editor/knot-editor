import assert from "node:assert/strict";
import { test } from "node:test";
import { parse, parseMessages } from "../src/blame.js";

const A = "a".repeat(40);
const B = "b".repeat(40);

const output = [
  `${A} 1 1 1`,
  "author Ann",
  "author-mail <ann@example.com>",
  "author-time 100",
  "author-tz +0000",
  "summary first",
  "filename f.txt",
  "\tone",
  `${B} 1 2 2`,
  "author Bob",
  "author-mail <bob@example.com>",
  "author-time 200",
  "summary second",
  "filename f.txt",
  "\ttwo",
  `${B} 3 3`,
  "\tthree",
  `${B} 9 4 1`,
  "\tfour\r",
  `${A} 2 5 1`,
  "\tfive",
  "",
].join("\n");

test("adjacent groups of one commit are one run, with each commit's headers once", () => {
  assert.deepEqual(parse(output), {
    runs: [
      { start: 0, end: 1, commit: A },
      { start: 1, end: 4, commit: B },
      { start: 4, end: 5, commit: A },
    ],
    commits: [
      { id: A, author: "Ann", email: "ann@example.com", date: 100000, summary: "first" },
      { id: B, author: "Bob", email: "bob@example.com", date: 200000, summary: "second" },
    ],
  });
});

test("content that looks like a header is not one", () => {
  const tricky = `${A} 1 1 1\nauthor Ann\nsummary s\n\tsummary not this\n${A} 2 2 1\n\tauthor nor this\n`;
  assert.equal(parse(tricky).commits[0]?.summary, "s");
  assert.deepEqual(parse(tricky).runs, [{ start: 0, end: 2, commit: A }]);
});

test("messages are read by commit ID and trimmed", () => {
  const messages = parseMessages(`${A}\nfirst\n\nbody\n\n\0${B}\nsecond\n\0`);
  assert.equal(messages.get(A), "first\n\nbody");
  assert.equal(messages.get(B), "second");
});
