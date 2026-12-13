import { derive, type Bindings, type Entry, type Platform } from "./preset.js";

const GO_TO_FILE = "workspace.go-to-file";
const NEXT_TAB = "workbench.next-tab";
const PREVIOUS_TAB = "workbench.previous-tab";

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
  ];
  switch (platform) {
    case "macos":
      return [
        ...shared,
        // cmd-e uses the selection for Find; cmd-t shows workspace symbols.
        ["cmd-e", null],
        ["cmd-t", null],
        ["cmd-alt-right", NEXT_TAB],
        ["cmd-alt-left", PREVIOUS_TAB],
      ];
    case "windows":
      return [...shared, ["ctrl-e", GO_TO_FILE], ["ctrl-q", null]];
    case "linux":
      return [...shared, ["ctrl-e", GO_TO_FILE]];
  }
}

export function vscodePreset(base: Bindings, platform: Platform) {
  return { name: "vscode", title: "VS Code", bindings: derive(base, entries(platform)) };
}
