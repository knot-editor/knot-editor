import assert from "node:assert/strict";
import { test } from "node:test";
import { block, LIMIT, stamp, trimmed } from "../src/outputText.js";

const entry = (command: string, output = "", failed = false) => ({ backend: "fake", repository: "file:///work", command, output, failed });

test("a command's block has its line, output, and result", () => {
  assert.equal(block(entry("git add -A -- a.txt")), "[fake] file:///work\n$ git add -A -- a.txt\nDone\n\n");
  assert.equal(block(entry("git commit", "hook said no", true)), "[fake] file:///work\n$ git commit\nhook said no\nFailed\n\n");
  assert.equal(block(entry("git fetch", "done\n")), "[fake] file:///work\n$ git fetch\ndone\nDone\n\n");
});

test("the log keeps its end, from the start of a line", () => {
  const line = "x".repeat(99) + "\n";
  const cut = trimmed(line.repeat(Math.ceil((LIMIT * 2) / line.length)) + "last\n");
  assert.ok(cut.length <= LIMIT && cut.length > LIMIT - line.length);
  assert.ok(cut.startsWith(line) && cut.endsWith("last\n"));
  assert.equal(trimmed("short\n"), "short\n");
});

test("a debug line's time has milliseconds", () => {
  assert.equal(stamp(new Date(2026, 0, 2, 3, 4, 5, 6)), "03:04:05.006");
});
