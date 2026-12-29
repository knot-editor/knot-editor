import assert from "node:assert/strict";
import { test } from "node:test";
import type { DiffHunk } from "knot";
import { contributionsOf, stagedFlags } from "../src/gutter.js";
import { hunk, lines } from "./hunks.js";

/** The marks of `hunks` over `text` as [start, end, color, style] of byte offsets. */
async function marks(text: string, hunks: DiffHunk[], staged?: boolean[]) {
  return (await contributionsOf(lines(text), hunks, staged)).map(({ range, gutter }) => [range.startByteOffset, range.endByteOffset, gutter?.color, gutter?.style]);
}

// "a\nb\nc\nd\ne\n" became "a\nB\nc\ne\nf\n".
const HUNKS = [hunk([1, 2], [1, 2]), hunk([3, 4], [3, 3]), hunk([5, 5], [4, 5])];
const TEXT = "a\nB\nc\ne\nf\n";

test("a change and an addition are bars over their lines, and a removal a wedge where the lines were", async () => {
  assert.deepEqual(await marks(TEXT, HUNKS), [
    [2, 3, "diff.modified", "bar"],
    [6, 6, "diff.removed", "deletion"],
    [8, 9, "diff.added", "bar"],
  ]);
});

test("a removal after the last line of a text without a final newline sits at its end", async () => {
  assert.deepEqual(await marks("a\nb", [hunk([2, 3], [2, 2])]), [[3, 3, "diff.removed", "deletion"]]);
});

test("each mark carries the change its hunk made and says what it did", async () => {
  const items = await contributionsOf(lines(TEXT), [hunk([1, 2], [1, 2]), hunk([3, 5], [3, 3]), hunk([6, 6], [4, 5])]);
  assert.deepEqual(items.map((item) => [item.change, item.gutter?.hover]), [
    ["modified", "1 line changed"],
    ["removed", "2 lines removed"],
    ["added", "1 line added"],
  ]);
});

test("a staged hunk is dimmed and says so", async () => {
  assert.deepEqual(await marks(TEXT, HUNKS, [true, true, false]), [
    [2, 3, "diff.modified.staged", "bar"],
    [6, 6, "diff.removed.staged", "deletion"],
    [8, 9, "diff.added", "bar"],
  ]);
  const [item] = await contributionsOf(lines(TEXT), HUNKS, [true]);
  assert.equal(item!.gutter?.hover, "1 line changed, staged");
});

test("a hunk is staged when no difference from the staged text touches its lines", () => {
  // The staged text "a\nB\nc\nd\ne\n" has the change, but not the removal and the addition.
  assert.deepEqual(stagedFlags(HUNKS, [hunk([3, 4], [3, 3]), hunk([5, 5], [4, 5])]), [true, false, false]);
  assert.deepEqual(stagedFlags(HUNKS, []), [true, true, true]);
});

test("a hunk the staged text holds only part of is unstaged", () => {
  // "a\nb\nc\n" became "a\nX\nY\nc\n", of which "a\nX\nb\nc\n" is staged.
  assert.deepEqual(stagedFlags([hunk([1, 2], [1, 3])], [hunk([2, 3], [2, 3])]), [false]);
});
