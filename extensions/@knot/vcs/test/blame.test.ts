import assert from "node:assert/strict";
import { test } from "node:test";
import type { DiffHunk } from "knot";
import { commitAt, describe, relativeDate, UNCOMMITTED, type Blame } from "../src/blame.js";

const hunk = (old: [number, number], now: [number, number]): DiffHunk =>
  ({ old: { start: old[0], end: old[1] }, new: { start: now[0], end: now[1] } }) as DiffHunk;

/** Lines 0-1 by `a`, 2-4 by `b`, 5 by `c`. */
const blame: Blame = {
  runs: [
    { start: 0, end: 2, commit: "a" },
    { start: 2, end: 5, commit: "b" },
    { start: 5, end: 6, commit: "c" },
  ],
  commits: [],
};

const lines = (hunks: DiffHunk[], count: number) => Array.from({ length: count }, (_, line) => commitAt(blame, hunks, line));

test("without hunks every line keeps its commit", () => {
  assert.deepEqual(lines([], 7), ["a", "a", "b", "b", "b", "c", undefined]);
});

test("lines of a modified hunk are uncommitted and the others stay", () => {
  assert.deepEqual(lines([hunk([2, 4], [2, 4])], 6), ["a", "a", null, null, "b", "c"]);
});

test("an added hunk shifts the lines after it", () => {
  assert.deepEqual(lines([hunk([1, 1], [1, 3])], 8), ["a", null, null, "a", "b", "b", "b", "c"]);
});

test("a removed hunk shifts the lines after it back", () => {
  assert.deepEqual(lines([hunk([1, 3], [1, 1])], 4), ["a", "b", "b", "c"]);
});

test("edits at the first and last lines", () => {
  const hunks = [hunk([0, 1], [0, 2]), hunk([5, 6], [6, 6])];
  assert.deepEqual(lines(hunks, 6), [null, null, "a", "b", "b", "b"]);
});

test("dates read as the largest whole unit", () => {
  const now = Date.UTC(2026, 11, 15);
  const ago = (milliseconds: number) => relativeDate(now - milliseconds, now);
  const minute = 60_000;
  const day = 24 * 60 * minute;
  assert.equal(ago(10_000), "just now");
  assert.equal(ago(minute), "1 minute ago");
  assert.equal(ago(5 * minute), "5 minutes ago");
  assert.equal(ago(3 * 60 * minute), "3 hours ago");
  assert.equal(ago(day), "1 day ago");
  assert.equal(ago(29 * day), "29 days ago");
  assert.equal(ago(95 * day), "3 months ago");
  assert.equal(ago(400 * day), "1 year ago");
  assert.equal(ago(-day), "just now");
});

test("a commit describes itself and an uncommitted line says so", () => {
  const commit = { id: "abc123", author: "Bob", email: "bob@example.com", date: 0, summary: "Fix it", message: "Fix it\n\nBecause." };
  const { text, hover } = describe(commit, 3 * 24 * 60 * 60_000);
  assert.equal(text, "Bob, 3 days ago • Fix it");
  assert.ok(hover!.startsWith("abc123\nBob <bob@example.com>\n"));
  assert.ok(hover!.endsWith("\n\nFix it\n\nBecause."));
  assert.deepEqual(describe(null, 0), { text: UNCOMMITTED, hover: null });
});
