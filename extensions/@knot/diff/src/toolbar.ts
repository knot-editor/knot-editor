// The diff tab's toolbar: the position among the differences, navigation, the
// unchanged-run toggle, the whitespace and layout switches, and the actions the
// opener supplies.
import type { CompositeToolbarItem, DiffHunk, JsonValue } from "knot";
import type { Side } from "./hunks.js";

/** A button the opener of a diff adds to its toolbar. */
export type OpenerAction = {
  readonly label: string;
  readonly icon: string;
  readonly command: string;
  readonly arguments?: JsonValue | undefined;
  readonly toggled?: boolean | undefined;
  readonly placement?: "start" | "end" | undefined;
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

const buttonOf = ({ label, icon, command, arguments: given, toggled }: OpenerAction): CompositeToolbarItem => ({
  label,
  icon,
  command,
  ...(given === undefined ? {} : { arguments: given }),
  ...(toggled === undefined ? {} : { toggled }),
});

/** The toolbar's items; the layout button shows the layout it switches to, and the fold button what it does next. */
export function toolbarOf(
  state: {
    hunks: readonly DiffHunk[];
    position: number;
    layout: "sideBySide" | "inline";
    collapsed: boolean;
    ignoreWhitespace: boolean;
    scrollLinked: boolean;
    /** Whether each side is an editable document, so a hunk can be applied to it. */
    editable: { original: boolean; modified: boolean };
  },
  actions: readonly OpenerAction[],
  commands: {
    previous: string;
    next: string;
    applyToLeft: string;
    applyToRight: string;
    layout: string;
    collapse: string;
    ignoreWhitespace: string;
    scrollLink: string;
  },
): CompositeToolbarItem[] {
  const { hunks, position, layout, collapsed, ignoreWhitespace, scrollLinked, editable } = state;
  return [
    {
      badge: {
        text: hunks.length === 0 ? "No differences" : `${position} / ${hunks.length}`,
        color: "text.muted",
      },
    },
    { label: "Previous Difference", icon: "diff.previous", command: commands.previous },
    { label: "Next Difference", icon: "diff.next", command: commands.next },
    { label: "Apply Hunk to Left", icon: "diff.applyToLeft", command: commands.applyToLeft, disabled: !editable.original },
    { label: "Apply Hunk to Right", icon: "diff.applyToRight", command: commands.applyToRight, disabled: !editable.modified },
    {
      label: collapsed ? "Expand Unchanged" : "Collapse Unchanged",
      icon: collapsed ? "diff.expand" : "diff.collapse",
      command: commands.collapse,
    },
    ...actions.filter((action) => action.placement !== "end").map(buttonOf),
    // How the diff is compared and shown sits apart, at the right.
    { spacer: true },
    ...actions.filter((action) => action.placement === "end").map(buttonOf),
    {
      label: "Ignore Whitespace",
      icon: "diff.ignoreWhitespace",
      command: commands.ignoreWhitespace,
      toggled: ignoreWhitespace,
    },
    {
      label: "Link Scrolling",
      icon: "diff.scrollLink",
      command: commands.scrollLink,
      toggled: scrollLinked,
      disabled: layout === "inline",
    },
    {
      label: layout === "inline" ? "Show Side by Side" : "Show Inline",
      icon: `diff.layout.${layout}`,
      command: commands.layout,
    },
  ];
}
