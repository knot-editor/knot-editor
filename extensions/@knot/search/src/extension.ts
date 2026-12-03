// Find in Files (cmd-shift-f, ctrl-shift-f elsewhere) searches the text of
// the window's roots from a picker. Alt-cmd-C, W, and R (ctrl-alt elsewhere)
// flip its case, whole word, and regular expression toggles.
import { commands, icons, keymaps, platform } from "knot";
import { CASE, findInFiles, REGEX, resetToggles, WORD } from "./findInFiles.js";

export const FIND_IN_FILES_COMMAND = "search.find-in-files";

/** A toggle's key as its tooltip shows it. */
function shortcut(letter: string): string {
  return platform === "macos" ? `⌥⌘${letter.toUpperCase()}` : `Ctrl+Alt+${letter.toUpperCase()}`;
}

export async function start() {
  resetToggles();
  await icons.define("search.case", { lucide: "case-sensitive" });
  await icons.define("search.word", { lucide: "whole-word" });
  await icons.define("search.regex", { lucide: "regex" });
  await commands.register(FIND_IN_FILES_COMMAND, (context) => findInFiles(context, shortcut), {
    title: "Find in Files…",
    keywords: ["search", "grep"],
    description: "Search the text of every file in the window's folders.",
  });
  const mod = platform === "macos" ? "cmd" : "ctrl";
  keymaps.bind(`${mod}-shift-f`, FIND_IN_FILES_COMMAND);
  for (const [letter, toggle] of [["c", CASE], ["w", WORD], ["r", REGEX]] as const) {
    keymaps.bind(`${mod}-alt-${letter}`, { name: "picker.toggle", arguments: { toggle } }, { view: "picker" });
  }
}
