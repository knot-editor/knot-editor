import { derive, type Bindings, type Entry, type Platform } from "./preset.js";

const SEARCH_EVERYWHERE = "workspace.search-everywhere";
const GO_TO_FILE = "workspace.go-to-file";
const GO_TO_SYMBOL = "editor.go-to-symbol";
const SHOW_DIFF = "vcs.showChanges";
const PALETTE = "workbench.show-command-palette";
const REPLACE = "editor.replace";
const DUPLICATE_LINE = "editor.copy-lines-down";
const DELETE_LINE = "editor.delete-lines";
const JOIN_LINES = "editor.join-lines";
const MOVE_LINES_UP = "editor.move-lines-up";
const MOVE_LINES_DOWN = "editor.move-lines-down";
const BLOCK_COMMENT = "editor.toggle-block-comment";
const BACK = "workbench.back";
const FORWARD = "workbench.forward";
const TERMINAL = "builtin.terminal.toggle";
const EXPAND_SELECTION = "editor.expand-selection";
const SHRINK_SELECTION = "editor.shrink-selection";

/** Knot's keys that IntelliJ's default keymap uses differently or not at all.
 * Where IntelliJ has a different key for a Knot command, the entry binds it;
 * its multiple-cursor and navigation keys have no Knot command. */
function entries(platform: Platform): Entry[] {
  const shared: Entry[] = [
    ["shift shift", SEARCH_EVERYWHERE],
    ["alt-f12", TERMINAL],
    // Move Line replaces Knot's alt-up and alt-down.
    ["alt-up", null, "editor"],
    ["alt-down", null, "editor"],
    ["shift-alt-up", MOVE_LINES_UP, "editor"],
    ["shift-alt-down", MOVE_LINES_DOWN, "editor"],
  ];
  switch (platform) {
    case "macos":
      return [
        ...shared,
        ["cmd-t", null],
        ["cmd-p", null],
        ["cmd-shift-o", null, "editor"],
        ["cmd-shift-o", GO_TO_FILE],
        ["cmd-alt-o", GO_TO_SYMBOL, "editor"],
        ["ctrl-g", null, "editor"],
        ["cmd-shift-p", null],
        ["f1", null],
        ["cmd-shift-a", PALETTE],
        ["alt-cmd-f", null, "editor"],
        ["alt-cmd-f", null, "bar"],
        ["cmd-d", DUPLICATE_LINE, "editor"],
        ["cmd-shift-d", SHOW_DIFF, "editor"],
        ["cmd-backspace", DELETE_LINE, "editor"],
        ["cmd-shift-k", null, "editor"],
        ["ctrl-j", null, "editor"],
        ["ctrl-shift-j", JOIN_LINES, "editor"],
        ["shift-alt-a", null, "editor"],
        ["cmd-alt-/", BLOCK_COMMENT, "editor"],
        ["alt-up", EXPAND_SELECTION, "editor"],
        ["alt-down", SHRINK_SELECTION, "editor"],
        // Collapse and Expand take over the zoom keys.
        ["cmd-alt-left", BACK],
        ["cmd-alt-right", FORWARD],
        ["cmd--", null],
        ["cmd-=", null],
        ["cmd-+", null],
        ["cmd--", "editor.fold", "editor"],
        ["cmd-=", "editor.unfold", "editor"],
        ["cmd-+", "editor.unfold", "editor"],
        ["cmd-shift--", "editor.fold-all", "editor"],
        ["cmd-shift-=", "editor.unfold-all", "editor"],
      ];
    case "windows":
    case "linux":
      return [
        ...shared,
        ["ctrl-shift-n", GO_TO_FILE],
        ["ctrl-p", null],
        ["ctrl-shift-o", null, "editor"],
        ["ctrl-alt-shift-n", GO_TO_SYMBOL, "editor"],
        ["ctrl-shift-p", null],
        ["f1", null],
        ["ctrl-shift-a", null, "editor"],
        ["ctrl-shift-a", PALETTE],
        ["ctrl-r", REPLACE, "editor"],
        ["ctrl-r", REPLACE, "bar"],
        ["ctrl-h", null, "editor"],
        ["ctrl-h", null, "bar"],
        ["ctrl-d", DUPLICATE_LINE, "editor"],
        ["ctrl-shift-d", SHOW_DIFF, "editor"],
        ["ctrl-y", null],
        ["ctrl-y", DELETE_LINE, "editor"],
        ["ctrl-shift-k", null, "editor"],
        ["ctrl-shift-/", BLOCK_COMMENT, "editor"],
        ["ctrl-alt-left", BACK],
        ["ctrl-alt-right", FORWARD],
        ["ctrl-shift-alt-up", null, "editor"],
        ["ctrl-shift-alt-down", null, "editor"],
        // Tool windows are numbered with alt, tabs move with alt-arrows.
        ["ctrl-1", null],
        ["ctrl-2", null],
        ["ctrl-3", null],
        ["ctrl-4", null],
        ["alt-1", "builtin.explorer.toggle"],
        ["alt-2", "vcs.changes.toggle"],
        ["alt-3", "builtin.outline.toggle"],
        ["alt-4", "builtin.bookmarks.toggle"],
        ["alt-right", "workbench.next-tab"],
        ["alt-left", "workbench.previous-tab"],
        ["ctrl-w", null],
        ["ctrl-w", EXPAND_SELECTION, "editor"],
        ["ctrl-shift-w", SHRINK_SELECTION, "editor"],
        ["ctrl-f4", "workbench.close-tab"],
        ["ctrl-b", null],
        ["ctrl-j", null],
        ["ctrl-q", null],
      ];
  }
}

export function intellijPreset(base: Bindings, platform: Platform) {
  return { name: "intellij", title: "IntelliJ IDEA", bindings: derive(base, entries(platform)) };
}
