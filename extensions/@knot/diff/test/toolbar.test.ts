import assert from "node:assert/strict";
import { test } from "node:test";
import type { DiffHunk } from "knot";
import { positionOf, toolbarOf } from "../src/toolbar.js";

const hunk = (old: [number, number], now: [number, number]): DiffHunk => ({
  old: { start: old[0], end: old[1] },
  new: { start: now[0], end: now[1] },
});
// A changed line, a removal after the second line, and an added line.
const hunks = [hunk([1, 2], [1, 2]), hunk([4, 5], [4, 4]), hunk([7, 7], [6, 7])];
const editable = { original: false, modified: true };
const commands = { previous: "p", next: "n", applyToLeft: "al", applyToRight: "ar", layout: "l", collapse: "c", ignoreWhitespace: "w", scrollLink: "k" };

test("the position is the hunk holding the caret line, else the next one, clamped to the last", () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5, 6, 7, 20].map((line) => positionOf(hunks, "modified", line)), [1, 1, 2, 2, 2, 3, 3, 3, 3]);
  assert.equal(positionOf(hunks, "original", 4), 2);
  assert.equal(positionOf([], "modified", 3), 0);
});

test("the toolbar shows the position, navigation, the opener's actions, then the layout it switches to at the right", () => {
  const actions = [{ label: "Stage File", icon: "git.stage", command: "git.stage", arguments: { path: "a" } }];
  const items = toolbarOf({ hunks, position: 2, layout: "sideBySide", collapsed: false, ignoreWhitespace: false, scrollLinked: true, editable }, actions, commands);
  assert.deepEqual(items, [
    { badge: { text: "2 / 3", color: "text.muted" } },
    { label: "Previous Difference", icon: "diff.previous", command: "p" },
    { label: "Next Difference", icon: "diff.next", command: "n" },
    { label: "Apply Hunk to Left", icon: "diff.applyToLeft", command: "al", disabled: true },
    { label: "Apply Hunk to Right", icon: "diff.applyToRight", command: "ar", disabled: false },
    { label: "Collapse Unchanged", icon: "diff.collapse", command: "c" },
    { label: "Stage File", icon: "git.stage", command: "git.stage", arguments: { path: "a" } },
    { spacer: true },
    { label: "Ignore Whitespace", icon: "diff.ignoreWhitespace", command: "w", toggled: false },
    { label: "Link Scrolling", icon: "diff.scrollLink", command: "k", toggled: true, disabled: false },
    { label: "Show Inline", icon: "diff.layout.sideBySide", command: "l" },
  ]);
  const inline = toolbarOf({ hunks: [], position: 0, layout: "inline", collapsed: true, ignoreWhitespace: true, scrollLinked: false, editable }, [], commands);
  assert.deepEqual(inline[0], { badge: { text: "No differences", color: "text.muted" } });
  assert.deepEqual(inline[5], { label: "Expand Unchanged", icon: "diff.expand", command: "c" });
  assert.deepEqual(inline[7], { label: "Ignore Whitespace", icon: "diff.ignoreWhitespace", command: "w", toggled: true });
  assert.deepEqual(inline[8], { label: "Link Scrolling", icon: "diff.scrollLink", command: "k", toggled: false, disabled: true });
  assert.equal((inline[9] as { label: string }).label, "Show Side by Side");
});

test("a toggled action is drawn pressed, and an end action sits after the spacer before Ignore Whitespace", () => {
  const actions = [
    { label: "Open File", icon: "o", command: "o" },
    { label: "Compare with Staged", icon: "s", command: "s", toggled: true, placement: "end" as const },
  ];
  const items = toolbarOf({ hunks: [], position: 0, layout: "sideBySide", collapsed: false, ignoreWhitespace: false, scrollLinked: true, editable }, actions, commands);
  assert.deepEqual(items.slice(6, 10), [
    { label: "Open File", icon: "o", command: "o" },
    { spacer: true },
    { label: "Compare with Staged", icon: "s", command: "s", toggled: true },
    { label: "Ignore Whitespace", icon: "diff.ignoreWhitespace", command: "w", toggled: false },
  ]);
});
