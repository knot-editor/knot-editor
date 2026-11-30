// The diff tab's toolbar: the position among the differences, navigation, the
// layout switch, and the actions the opener supplies.
import type { CompositeToolbarItem, DiffHunk, JsonValue } from "knot";
import type { Side } from "./hunks.js";

/** A button the opener of a diff adds to its toolbar. */
export type OpenerAction = {
  readonly label: string;
  readonly icon: string;
  readonly command: string;
  readonly arguments?: JsonValue | undefined;
};

/** The 1-based index of the hunk holding `line` of `side`, else of the next one, clamped to the last; 0 without hunks. */
export function positionOf(hunks: readonly DiffHunk[], side: Side, line: number): number {
  if (hunks.length === 0) return 0;
  const index = hunks.findIndex((hunk) => {
    const range = side === "original" ? hunk.old : hunk.new;
    // An empty range is a boundary at its start line.
    return Math.max(range.end, range.start + 1) > line;
  });
  return index < 0 ? hunks.length : index + 1;
}

/** The toolbar's items; the layout button shows the layout it switches to. */
export function toolbarOf(
  state: { hunks: readonly DiffHunk[]; position: number; layout: "sideBySide" | "inline" },
  actions: readonly OpenerAction[],
  commands: { previous: string; next: string; layout: string },
): CompositeToolbarItem[] {
  const { hunks, position, layout } = state;
  return [
    {
      badge: {
        text: hunks.length === 0 ? "No differences" : `${position} / ${hunks.length}`,
        color: "text.muted",
      },
    },
    { label: "Previous Difference", icon: "diff.previous", command: commands.previous },
    { label: "Next Difference", icon: "diff.next", command: commands.next },
    ...actions.map(({ label, icon, command, arguments: given }) => ({
      label,
      icon,
      command,
      ...(given === undefined ? {} : { arguments: given }),
    })),
    // How the diff is shown sits apart, at the right.
    { spacer: true },
    {
      label: layout === "inline" ? "Show Side by Side" : "Show Inline",
      icon: `diff.layout.${layout}`,
      command: commands.layout,
    },
  ];
}
