// Go to File: type part of a path to list the matching files of the window's
// roots, recently active ones first; Enter opens the highlighted one in the
// pane the command ran from. Open Recent lists every recently active file. A
// search button at the toolbar's right runs Go to File. Go to File and Search
// Everywhere are one picker over buffers, files, and commands, started on its
// Files and All tabs, and Go to Buffer (cmd-alt-p) on Buffers. Go to Line
// starts it on its Line tab and Go to Symbol (cmd-shift-o) on its Symbols
// tab, and both need an editor. The `workspace` contract offers the rows of
// the list tabs to other packages.
import { commands, documents, icons, workbench, workspaces } from "knot";
import type { CommandContext } from "knot";
import { workspace } from "./contract.js";
import { actionRows, buffersRows, filesRows, listProvider } from "./lists.js";
import { recordActive } from "./recent.js";
import { OPEN_FILE } from "./welcomeSection.js";
import { searchEverywhere } from "./searchEverywhere.js";
import { ALL_TAB, RECENT_TABS, clearRecent, recentRows } from "./openRecent.js";

export const COMMAND = "workspace.go-to-file";
export const GO_TO_BUFFER_COMMAND = "workspace.go-to-buffer";
export const OPEN_RECENT_COMMAND = "workspace.open-recent";
export const OPEN_RECENT_ALL_COMMAND = "workspace.open-recent-all";
export const SEARCH_EVERYWHERE_COMMAND = "workspace.search-everywhere";
export const GO_TO_LINE_COMMAND = "editor.go-to-line";
export const GO_TO_SYMBOL_COMMAND = "editor.go-to-symbol";
export const CLEAR_RECENT_COMMAND = "workspace.clear-recent-files";
export const SEARCH_ICON = "toolbar.search";

function goToFile(context: CommandContext) {
  return searchEverywhere({ ...context, arguments: { tab: "files" } });
}

function goToBuffer(context: CommandContext) {
  return searchEverywhere({ ...context, arguments: { tab: "buffers" } });
}

function goToLine(context: CommandContext) {
  return searchEverywhere({ ...context, arguments: { tab: "line" } });
}

function goToSymbol(context: CommandContext) {
  return searchEverywhere({ ...context, arguments: { tab: "symbols" } });
}

async function openRecent({ target, arguments: argument }: CommandContext) {
  const workspace = await workspaces.get(target.windowTarget);
  const items = await recentRows((workspace?.roots ?? []).map((root) => root.uri));
  const tab = (argument as { readonly tab?: unknown } | null)?.tab;
  const initialTab = RECENT_TABS.find((candidate) => candidate.id === tab)?.id;
  const result = await workbench.showPicker({
    title: "Open Recent",
    items,
    tabs: RECENT_TABS,
    badgeSide: "end",
    ...(initialTab === undefined ? {} : { initialTab }),
  });
  if (result.kind === "selected") await documents.open(result.id);
}

export async function start() {
  await workbench.observe(recordActive);
  await workspace.serve(listProvider({
    files: filesRows,
    buffers: buffersRows,
    actions: (lists, query) => actionRows(lists.available, query),
  }));
  await commands.register(COMMAND, goToFile, {
    title: "Go to File…",
    keywords: ["quick open"],
    description: "Open a file by typing part of its path.",
  });
  await commands.register(SEARCH_EVERYWHERE_COMMAND, searchEverywhere, {
    title: "Search Everywhere…",
    description: "Find a file or a command by typing part of its name.",
  });
  await commands.register(GO_TO_BUFFER_COMMAND, goToBuffer, {
    title: "Go to Buffer…",
    description: "Switch to an open document by typing part of its title.",
  });
  await commands.register(GO_TO_LINE_COMMAND, goToLine, {
    title: "Go to Line…",
    keywords: ["goto line"],
    when: ["view:editor"],
    description: "Move the cursor to a line and column.",
  });
  await commands.register(GO_TO_SYMBOL_COMMAND, goToSymbol, {
    title: "Go to Symbol…",
    keywords: ["outline", "function", "definition"],
    when: ["view:editor"],
    description: "Jump to a function, type, or heading of the document.",
  });
  await commands.register(OPEN_FILE, async ({ arguments: argument }) => {
    await documents.open((argument as { uri: string }).uri);
  }, { palette: false });
  await commands.register(OPEN_RECENT_COMMAND, openRecent, {
    title: "Open Recent…",
    description: "Open one of the recently active files.",
  });
  await commands.register(OPEN_RECENT_ALL_COMMAND, (context) => openRecent({ ...context, arguments: { tab: ALL_TAB.id } }), {
    title: "Open Recent in All Projects…",
    description: "Open one of the recently active files of every project.",
  });
  await commands.register(CLEAR_RECENT_COMMAND, () => clearRecent(), {
    title: "Clear Recent Files",
    description: "Forget the recently active files.",
  });
  await icons.define(SEARCH_ICON, { lucide: "search" });
  await workbench.registerStatusItem("go-to-file", {
    text: "",
    icon: SEARCH_ICON,
    tooltip: "Go to File",
    command: { name: COMMAND },
    side: "right",
    placement: "toolbar",
  });
}
