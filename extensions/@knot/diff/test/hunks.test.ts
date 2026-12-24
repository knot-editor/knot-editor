import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { buffers } from "knot";
import type { DiffHunk } from "knot";
import * as host from "knot/testing";
import {
  blocksOf,
  collapsedRuns,
  connectorLinks,
  decorationsOf,
  endLine,
  foldOverlapsHunk,
  hunkAtLine,
  hunkEdit,
  mirroredFolds,
  scrollLink,
  stagedFlags,
  targetLine,
} from "../src/hunks.js";

beforeEach(() => host.reset());

const hunk = (old: [number, number], now: [number, number]): DiffHunk => ({
  old: { start: old[0], end: old[1] },
  new: { start: now[0], end: now[1] },
});
// A line changed, a line removed after the second, and a line added.
const hunks = [hunk([1, 2], [1, 2]), hunk([4, 5], [4, 4]), hunk([7, 7], [6, 7])];

test("the strip colors each link by what its hunk does", () => {
  assert.deepEqual(
    connectorLinks(hunks).map((link) => link.color),
    ["diff.modified.background", "diff.removed.background", "diff.added.background"],
  );
  assert.deepEqual(connectorLinks(hunks)[1]!.first, { start: 4, end: 5 });
});

test("the strip's arrows apply each hunk only to an editable side", () => {
  assert.deepEqual(connectorLinks(hunks)[0]!.actions, []);
  const [removal] = connectorLinks([hunks[1]!], [], { toRight: "right", toLeft: null });
  assert.deepEqual(removal!.actions, [
    {
      edge: "first",
      icon: "diff.applyToRight",
      label: "Apply Hunk to Right",
      command: "right",
      arguments: { side: "original", line: 4 },
    },
  ]);
  const [insertion] = connectorLinks([hunks[2]!], [], { toRight: null, toLeft: "left" });
  assert.deepEqual(
    insertion!.actions?.map((action) => [action.edge, action.command, action.arguments]),
    [["second", "left", { side: "modified", line: 6 }]],
  );
});

test("the scroll link maps the original's lines to the modified's", () => {
  assert.deepEqual(scrollLink(hunks), {
    first: "original",
    second: "modified",
    map: hunks.map((entry) => ({ first: entry.old, second: entry.new })),
  });
});

test("a side's bands cover the hunk's lines and its wedges sit at the boundary", async () => {
  host.openWindow();
  const old = await buffers.create({ text: "a\nb\nc\nd\ne\n" });
  const now = await buffers.create({ text: "a\nB\nc\n" });
  const changes = [hunk([1, 2], [1, 2]), hunk([3, 5], [3, 3])];
  assert.deepEqual(await decorationsOf(old, changes, "original"), [
    { range: { startByteOffset: 2, endByteOffset: 3 }, decoration: { color: "diff.modified.background", style: "line" } },
    { range: { startByteOffset: 6, endByteOffset: 9 }, decoration: { color: "diff.removed.background", style: "line" } },
  ]);
  assert.deepEqual(await decorationsOf(now, changes, "modified"), [
    { range: { startByteOffset: 2, endByteOffset: 3 }, decoration: { color: "diff.modified.background", style: "line" } },
    { range: { startByteOffset: 6, endByteOffset: 6 }, gutter: { color: "diff.removed", style: "deletion" } },
  ]);
  assert.deepEqual(await decorationsOf(now, [], "modified"), []);
});

test("an added line leaves a wedge on the original side", async () => {
  host.openWindow();
  const old = await buffers.create({ text: "a\nc\n" });
  assert.deepEqual(await decorationsOf(old, [hunk([1, 1], [1, 2])], "original"), [
    { range: { startByteOffset: 2, endByteOffset: 2 }, gutter: { color: "diff.added", style: "deletion" } },
  ]);
});

test("next and previous follow the side's own lines and report the ends", () => {
  assert.equal(targetLine(hunks, "modified", 9, 0, "next"), 1);
  assert.equal(targetLine(hunks, "modified", 9, 1, "next"), 4);
  assert.equal(targetLine(hunks, "modified", 9, 6, "next"), null);
  assert.equal(targetLine(hunks, "modified", 9, 4, "previous"), 1);
  assert.equal(targetLine(hunks, "modified", 9, 1, "previous"), null);
  // The original's hunks start at other lines.
  assert.equal(targetLine(hunks, "original", 9, 4, "next"), 7);
  assert.equal(targetLine([], "modified", 9, 0, "next"), null);
});

test("a hunk past the last line of a side is reached at that line", () => {
  // The hunk at the end has no lines on one side, whose text is two lines without a final newline.
  const first = hunk([0, 1], [0, 1]);
  const ends = { modified: hunk([2, 3], [2, 2]), original: hunk([2, 2], [2, 3]) };
  for (const side of ["modified", "original"] as const) {
    const found = [first, ends[side]];
    assert.equal(targetLine(found, side, 2, 0, "next"), 1);
    assert.equal(targetLine(found, side, 2, 1, "next"), null);
    assert.equal(targetLine(found, side, 2, 1, "previous"), 0);
    assert.equal(targetLine([ends[side]], side, 2, 1, "previous"), null);
  }
});

test("the end lines are those of the first and last hunk on the side", () => {
  assert.equal(endLine(hunks, "modified", "first"), 1);
  assert.equal(endLine(hunks, "modified", "last"), 6);
  assert.equal(endLine(hunks, "original", "last"), 7);
  assert.equal(endLine([], "modified", "first"), null);
});

test("the inline rows put each hunk's original lines above the modified line, skipping additions", async () => {
  const original = await buffers.create({ text: "a\nb\nc\nd\ne\nf\ng\nh\n" });
  assert.deepEqual(
    blocksOf(hunks, original).map(({ line, lines, color }) => ({ line, lines, color })),
    [
      { line: 1, lines: { start: 1, end: 2 }, color: "diff.removed.background" },
      { line: 4, lines: { start: 4, end: 5 }, color: "diff.removed.background" },
    ],
  );
});

test("the inline rows highlight the original's changed words, dimmer when staged", async () => {
  const original = await buffers.create({ text: "a\nfoo bar\nc\n" });
  const ranges = [{ startByteOffset: 6, endByteOffset: 9 }];
  const changed = { ...hunk([1, 2], [1, 2]), oldRanges: ranges, newRanges: ranges };
  assert.deepEqual(blocksOf([changed], original)[0]!.highlights, [{ range: ranges[0], color: "diff.removed.inline" }]);
  assert.deepEqual(blocksOf([changed], original, [true])[0]!.highlights, [
    { range: ranges[0], color: "diff.removed.inline.staged" },
  ]);
  assert.deepEqual(blocksOf([hunk([1, 2], [1, 2])], original)[0]!.highlights, []);
});

test("hunks the staged text already holds are staged, and a partly staged one is not", () => {
  const all = [hunk([1, 2], [1, 2]), hunk([4, 5], [4, 5]), hunk([7, 7], [7, 9])];
  // The staged text against the modified one differs only in the second hunk.
  assert.deepEqual(stagedFlags(all, [hunk([4, 5], [4, 5])]), [true, false, true]);
  assert.deepEqual(stagedFlags(all, []), [true, true, true]);
});

test("a removal is staged unless the staged text differs at its boundary", () => {
  const removal = hunk([3, 4], [3, 3]);
  assert.deepEqual(stagedFlags([removal], [hunk([3, 3], [3, 4])]), [false]);
  assert.deepEqual(stagedFlags([removal], [hunk([5, 6], [5, 6])]), [true]);
});

test("staged hunks use the dimmer colors in the strip, the blocks, and the bands", async () => {
  const hunks = [hunk([1, 2], [1, 2]), hunk([4, 5], [4, 4])];
  assert.deepEqual(
    connectorLinks(hunks, [true, false]).map((link) => link.color),
    ["diff.modified.background.staged", "diff.removed.background"],
  );
  const original = await buffers.create({ text: "a\nb\nc\nd\ne\n" });
  assert.deepEqual(
    blocksOf(hunks, original, [false, true]).map((block) => block.color),
    ["diff.removed.background", "diff.removed.background.staged"],
  );
  const modified = await buffers.create({ text: "a\nB\nc\nd\n" });
  const items = await decorationsOf(modified, hunks, "modified", [true, true]);
  assert.deepEqual(
    items.map((item) => item.decoration?.color ?? item.gutter?.color),
    ["diff.modified.background.staged", "diff.removed.staged"],
  );
});

test("changed words are painted over the line band of their side, dimmer when staged", async () => {
  host.openWindow();
  const old = await buffers.create({ text: "a\nfoo bar\nc\n" });
  const now = await buffers.create({ text: "a\nfoo baz\nc\n" });
  const changed: DiffHunk = {
    ...hunk([1, 2], [1, 2]),
    oldRanges: [{ startByteOffset: 6, endByteOffset: 9 }],
    newRanges: [{ startByteOffset: 6, endByteOffset: 9 }],
  };
  const word = (color: string) => ({
    range: { startByteOffset: 6, endByteOffset: 9 },
    decoration: { color, style: "background" },
  });
  assert.deepEqual((await decorationsOf(old, [changed], "original")).slice(1), [word("diff.removed.inline")]);
  assert.deepEqual((await decorationsOf(now, [changed], "modified")).slice(1), [word("diff.added.inline")]);
  assert.deepEqual((await decorationsOf(now, [changed], "modified", [true])).slice(1), [word("diff.added.inline.staged")]);
  // Insertions and removals carry no ranges, so only their band or wedge shows.
  assert.equal((await decorationsOf(now, [hunk([1, 1], [1, 2])], "modified")).length, 1);
});

// Ten lines are added after line 10 of a hundred, and one line of the rest changes.
const long = [hunk([10, 10], [10, 20]), hunk([60, 61], [70, 71])];

test("runs longer than twice the context and three keep the context beside hunks and hide the rest", () => {
  assert.deepEqual(collapsedRuns(long, "original", 100, 3), [
    { start: 0, end: 6 },
    { start: 13, end: 56 },
    { start: 64, end: 99 },
  ]);
  assert.deepEqual(collapsedRuns(long, "modified", 110, 3), [
    { start: 0, end: 6 },
    { start: 23, end: 66 },
    { start: 74, end: 109 },
  ]);
});

test("a run of exactly the limit stays, and no hunks hide nothing", () => {
  // The runs hold 9 lines, the limit for a context of 3.
  const near = [hunk([5, 6], [5, 6]), hunk([15, 16], [15, 16])];
  assert.deepEqual(collapsedRuns(near, "modified", 25, 3), []);
  // One more trailing line passes the limit; the run keeps the context beside the hunk.
  assert.deepEqual(collapsedRuns(near, "modified", 26, 3), [{ start: 19, end: 25 }]);
  assert.deepEqual(collapsedRuns([], "modified", 500, 3), []);
  assert.deepEqual(collapsedRuns(long, "modified", 110, 0).length, 3);
});

test("folds of one side land on the same lines of the other, shifted by the hunks before them", () => {
  const original = collapsedRuns(long, "original", 100, 3);
  const modified = collapsedRuns(long, "modified", 110, 3);
  assert.deepEqual(mirroredFolds(long, "original", original), modified);
  assert.deepEqual(mirroredFolds(long, "modified", modified), original);
  // A revealed part of a fold keeps the lines the fold still has.
  assert.deepEqual(mirroredFolds(long, "modified", [{ start: 43, end: 66 }]), [{ start: 33, end: 56 }]);
});

test("a fold that is not inside one unchanged run has no counterpart", () => {
  assert.deepEqual(mirroredFolds(long, "modified", [{ start: 5, end: 12 }, { start: 68, end: 72 }]), []);
});

test("a fold overlaps a hunk when a changed line or a boundary lies within it", () => {
  assert.equal(foldOverlapsHunk(long, "modified", { start: 23, end: 66 }), false);
  assert.equal(foldOverlapsHunk(long, "modified", { start: 23, end: 70 }), true);
  // The insertion boundary at line 10 of the original is inside a fold over lines 5 through 12, and not at a fold's edge.
  assert.equal(foldOverlapsHunk(long, "original", { start: 5, end: 12 }), true);
  assert.equal(foldOverlapsHunk(long, "original", { start: 10, end: 20 }), false);
});

test("an edit gives the target's lines the source's, with terminators", () => {
  const source = "a\nb\nc\nd\n";
  // A replacement, a removal from the target, and an insertion into it.
  assert.deepEqual(hunkEdit(hunk([1, 2], [1, 3]), "original", source, "a\nX\nY\nc\nd\n"), {
    range: { startByteOffset: 2, endByteOffset: 6 },
    text: "b\n",
  });
  assert.deepEqual(hunkEdit(hunk([1, 1], [1, 2]), "original", source, "a\nX\nb\n"), {
    range: { startByteOffset: 2, endByteOffset: 4 },
    text: "",
  });
  assert.deepEqual(hunkEdit(hunk([2, 3], [2, 2]), "original", source, "a\nb\nd\n"), {
    range: { startByteOffset: 4, endByteOffset: 4 },
    text: "c\n",
  });
  // Multi-byte text counts bytes.
  assert.deepEqual(hunkEdit(hunk([1, 2], [1, 2]), "modified", "x\nb\n", "é\né\n"), {
    range: { startByteOffset: 3, endByteOffset: 6 },
    text: "b\n",
  });
});

test("a missing final newline moves with the lines, and an insertion after one adds the newline", () => {
  // The source's last line has none: the target loses its own.
  assert.deepEqual(hunkEdit(hunk([1, 2], [1, 2]), "original", "a\nb", "a\nB\n"), {
    range: { startByteOffset: 2, endByteOffset: 4 },
    text: "b",
  });
  // The target's last line has none: it gains the source's.
  assert.deepEqual(hunkEdit(hunk([1, 2], [1, 2]), "original", "a\nb\n", "a\nB"), {
    range: { startByteOffset: 2, endByteOffset: 3 },
    text: "b\n",
  });
  assert.deepEqual(hunkEdit(hunk([2, 3], [2, 2]), "original", "a\nb\nc\n", "a\nb"), {
    range: { startByteOffset: 3, endByteOffset: 3 },
    text: "\nc\n",
  });
});

test("a hunk is found by a line it holds, else the empty range at the line", () => {
  assert.equal(hunkAtLine(hunks, "modified", 9, 1), hunks[0]);
  assert.equal(hunkAtLine(hunks, "modified", 9, 4), hunks[1]);
  assert.equal(hunkAtLine(hunks, "original", 9, 7), hunks[2]);
  assert.equal(hunkAtLine(hunks, "modified", 9, 3), null);
});

test("a hunk past the last line of a side is found at that line and at its own start", () => {
  // The side's text is two lines without a final newline.
  const ends = { modified: hunk([2, 3], [2, 2]), original: hunk([2, 2], [2, 3]) };
  for (const side of ["modified", "original"] as const) {
    assert.equal(hunkAtLine([ends[side]], side, 2, 1), ends[side]);
    assert.equal(hunkAtLine([ends[side]], side, 2, 2), ends[side]);
    assert.equal(hunkAtLine([ends[side]], side, 2, 0), null);
  }
  // Another removal starts at the last line itself.
  const both = [hunk([1, 2], [1, 1]), hunk([3, 4], [2, 2])];
  assert.equal(hunkAtLine(both, "modified", 2, 1), both[0]);
  assert.equal(hunkAtLine(both, "modified", 2, 2), both[1]);
});
