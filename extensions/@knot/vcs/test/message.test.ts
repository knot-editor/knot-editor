import assert from "node:assert/strict";
import { test } from "node:test";
import { joinLines, splitMessage } from "../src/message.js";

test("a message splits into its subject and its body", () => {
  assert.deepEqual(splitMessage("Fix it\n"), { subject: "Fix it", body: "" });
  assert.deepEqual(splitMessage("Fix a long\nsubject\n\nWhy it\nbroke.\n"), { subject: "Fix a long subject", body: "Why it broke." });
  assert.deepEqual(splitMessage("Fix it\r\n\r\nWhy.\r\n"), { subject: "Fix it", body: "Why." });
  assert.deepEqual(splitMessage(""), { subject: "", body: "" });
});

test("the lines of a paragraph are joined, and blank lines stay", () => {
  assert.equal(joinLines("One\ntwo\nthree.\n\nFour\nfive."), "One two three.\n\nFour five.");
});

test("list items and indented lines keep their breaks", () => {
  assert.equal(joinLines("Some:\n- one\n- two\n1. three"), "Some:\n- one\n- two\n1. three");
  assert.equal(joinLines("Run:\n    just check\n    just run\nand look."), "Run:\n    just check\n    just run\nand look.");
});

test("only the trailers at the end keep their breaks", () => {
  assert.equal(joinLines("Why.\n\nRelease-note: One.\nCo-authored-by: Ada"), "Why.\n\nRelease-note: One.\nCo-authored-by: Ada");
  assert.equal(joinLines("Note: this\nis text.\n\nEnd."), "Note: this is text.\n\nEnd.");
});
