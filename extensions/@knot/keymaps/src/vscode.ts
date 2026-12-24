import { derive, type Bindings, type Entry, type Platform } from "./preset.js";

const GO_TO_FILE = "workspace.go-to-file";
const NEXT_TAB = "workbench.next-tab";
const PREVIOUS_TAB = "workbench.previous-tab";
const BACK = "workbench.back";
const FORWARD = "workbench.forward";
const MOVE_LINES_UP = "editor.move-lines-up";
const MOVE_LINES_DOWN = "editor.move-lines-down";
const COPY_LINES_UP = "editor.copy-lines-up";
const COPY_LINES_DOWN = "editor.copy-lines-down";
const EXPAND_SELECTION = "editor.expand-selection";
const SHRINK_SELECTION = "editor.shrink-selection";

/** Knot's keys that VS Code uses differently or not at all. Where VS Code has
 * a different key for a Knot command, the entry binds it. */
function entries(platform: Platform): Entry[] {
  const mod = platform === "macos" ? "cmd" : "ctrl";
  const shared: Entry[] = [
    // Multiple cursors have no Knot command.
    [`${mod}-d`, null, "editor"],
    // Knot's fixed tool window numbers; VS Code focuses editor groups.
    [`${mod}-1`, null],
    [`${mod}-2`, null],
    [`${mod}-3`, null],
    [`${mod}-4`, null],
    // VS Code binds these chords to editor group commands Knot does not have.
    [`${mod}-k right`, null],
    [`${mod}-k down`, null],
    [`${mod}-k left`, null],
    [`${mod}-k up`, null],
    [`${mod}-k =`, null],
    [`${mod}-k -`, null],
    [`${mod}-k 0`, null],
    [`${mod}-k o`, null],
    [`${mod}-k w`, null],
    [`${mod}-k shift-left`, null],
    [`${mod}-k shift-right`, null],
    [`${mod}-k shift-up`, null],
    [`${mod}-k shift-down`, null],
    [`${mod}-shift-e`, null],
    // Outdent and Indent return to VS Code's keys.
    [`${mod}-[`, "editor.outdent-lines", "editor"],
    [`${mod}-]`, "editor.indent-lines", "editor"],
    [`${mod}-[`, null],
    [`${mod}-]`, null],
    // Knot follows IntelliJ for Move Lines and Expand and Shrink Selection.
    ["alt-up", MOVE_LINES_UP, "editor"],
    ["alt-down", MOVE_LINES_DOWN, "editor"],
    // Knot follows IntelliJ for the hunk keys too.
    ["f7", null, "editor"],
    ["shift-f7", null, "editor"],
    ["f7", null, "editor", "diff"],
    ["shift-f7", null, "editor", "diff"],
    ["alt-f5", "vcs.nextHunk", "editor"],
    ["shift-alt-f5", "vcs.previousHunk", "editor"],
    ["alt-f5", "diff.nextHunk", "editor", "diff"],
    ["shift-alt-f5", "diff.previousHunk", "editor", "diff"],
  ];
  // Copy Lines takes Knot's Move Lines keys, except on Linux.
  const copyLines: Entry[] = [
    ["shift-alt-up", COPY_LINES_UP, "editor"],
    ["shift-alt-down", COPY_LINES_DOWN, "editor"],
  ];
  const pcSelection: Entry[] = [
    ["ctrl-w", null, "editor"],
    ["ctrl-shift-w", null, "editor"],
    ["shift-alt-right", EXPAND_SELECTION, "editor"],
    ["shift-alt-left", SHRINK_SELECTION, "editor"],
  ];
  const history: Entry[] = [
    ["alt-left", BACK],
    ["alt-right", FORWARD],
  ];
  switch (platform) {
    case "macos":
      return [
        ...shared,
        ...copyLines,
        ["ctrl-shift-cmd-right", EXPAND_SELECTION, "editor"],
        ["ctrl-shift-cmd-left", SHRINK_SELECTION, "editor"],
        // cmd-e uses the selection for Find; cmd-t shows workspace symbols.
        ["cmd-e", null],
        ["cmd-t", null],
        ["cmd-alt-right", NEXT_TAB],
        ["cmd-alt-left", PREVIOUS_TAB],
        ["ctrl--", BACK],
        ["ctrl-shift--", FORWARD],
      ];
    case "windows":
      return [...shared, ...copyLines, ...pcSelection, ["ctrl-e", GO_TO_FILE], ["ctrl-q", null], ...history];
    case "linux":
      return [
        ...shared,
        ["shift-alt-up", null, "editor"],
        ["shift-alt-down", null, "editor"],
        ["ctrl-shift-alt-up", COPY_LINES_UP, "editor"],
        ["ctrl-shift-alt-down", COPY_LINES_DOWN, "editor"],
        ...pcSelection,
        ["ctrl-e", GO_TO_FILE],
        ...history,
      ];
  }
}

export function vscodePreset(base: Bindings, platform: Platform) {
  return { name: "vscode", title: "VS Code", bindings: derive(base, entries(platform)) };
}
