// Find in Files (cmd-shift-f, ctrl-shift-f elsewhere) searches the text of
// the window's roots from a picker, and Cmd+Enter in it opens the search in a
// results tab. Alt-cmd-C, W, and R (ctrl-alt elsewhere) flip the case, whole
// word, and regular expression toggles of the picker or of a results tab's
// bar; F4 and Shift+F4 open the next and previous result of the last tab.
// A folder's context menu offers Find in Folder, a results tab kept to it.
import { commands, icons, keymaps, menus, platform, themes } from "knot";
import { findInFiles, resetToggles } from "./findInFiles.js";
import { FIND_IN_FOLDER_COMMAND, findInFolder } from "./findInFolder.js";
import { CASE, REGEX, WORD } from "./options.js";
import { UNTITLED_COLOR } from "./results.js";
import { NEXT_RESULT, PREVIOUS_RESULT, RESULTS_BAR, startResults, TOGGLE_RESULTS_OPTION } from "./resultsTab.js";

export const FIND_IN_FILES_COMMAND = "search.find-in-files";

export async function start() {
  resetToggles();
  await icons.define("search.case", { lucide: "case-sensitive" });
  await icons.define("search.word", { lucide: "whole-word" });
  await icons.define("search.regex", { lucide: "regex" });
  await icons.define("search.tab", { lucide: "text-search" });
  await icons.define("search.previous", { lucide: "arrow-up" });
  await icons.define("search.next", { lucide: "arrow-down" });
  await icons.define("search.refresh", { lucide: "refresh-cw" });
  await themes.defineColor({
    key: UNTITLED_COLOR,
    description: "The heading of an unsaved document's matches in a search results tab.",
    defaults: { dark: "#b891e6", light: "#7a3fb0" },
  });
  await startResults();
  await commands.register(FIND_IN_FILES_COMMAND, findInFiles, {
    title: "Find in Files…",
    keywords: ["search", "grep"],
    description: "Search the text of every file in the window's folders.",
  });
  const mod = platform === "macos" ? "cmd" : "ctrl";
  await commands.register(FIND_IN_FOLDER_COMMAND, findInFolder, {
    title: "Find in Folder…",
    description: "Search the text of the files in the selected folder.",
    palette: false,
  });
  await menus.add("resource", { command: FIND_IN_FOLDER_COMMAND, when: ["!resource:file"], group: "1_reveal", order: 3 });
  keymaps.bind(`${mod}-shift-f`, FIND_IN_FILES_COMMAND);
  keymaps.bind("f4", NEXT_RESULT);
  keymaps.bind("shift-f4", PREVIOUS_RESULT);
  for (const [letter, toggle] of [["c", CASE], ["w", WORD], ["r", REGEX]] as const) {
    keymaps.bind(`${mod}-alt-${letter}`, { name: "picker.toggle", arguments: { toggle } }, { view: "picker" });
    keymaps.bind(
      `${mod}-alt-${letter}`,
      { name: TOGGLE_RESULTS_OPTION, arguments: { toggle } },
      { view: "bar", context: RESULTS_BAR },
    );
  }
}
