import { commands, documents, keymaps, settings, uris, windows, workspaces } from "knot";
import type { CommandContext, DocumentId, JsonValue, ViewNodeInfo, WindowTarget } from "knot";
import { describe, report } from "./actions.js";
import { activeFile, revealFile } from "./reveal.js";
import { splitIn } from "./chains.js";
import {
  ACTIVATE,
  JOIN_CHAIN,
  OPEN_FOLDER,
  OPEN_SELECTION,
  folderOf,
  parseRowId,
  REVEAL_ACTIVE,
  SPLIT_CHAIN,
  VIEW_ID,
} from "./rows.js";
import { AUTO_REVEAL, COMPACT_FOLDERS, OPEN_IN_NEW_WINDOW, SHOW_IGNORED } from "./settings.js";
import type { ExplorerState } from "./state.js";
import { TOGGLE_AUTO_REVEAL, TOGGLE_COMPACT } from "./tree.js";
import { refreshFolder } from "./watch.js";

function object(value: JsonValue): Record<string, JsonValue> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, JsonValue>)
    : null;
}

/** The gesture a tree row's command was activated with, or null for a call
 * that did not come from a row. */
function gestureOf(args: JsonValue): string | null {
  const gesture = object(args)?.gesture;
  return typeof gesture === "string" ? gesture : null;
}

function uriOf(args: JsonValue): string | null {
  const payload = object(args)?.arguments;
  const uri = payload === undefined || payload === null ? null : object(payload)?.uri;
  return typeof uri === "string" ? uri : null;
}

async function openRow({ target, arguments: args }: CommandContext) {
  const uri = uriOf(args);
  if (uri === null) return;
  const window = target.windowTarget;
  switch (gestureOf(args)) {
    case "click":
      // The tree keeps the focus, so typing still searches it.
      await documents.open(uri, { target: window, preview: true, focus: false });
      break;
    case "doubleClick":
    case "enter":
      await documents.open(uri, { target: window });
      break;
    case "middleClick":
      await documents.open(uri, { target: window, focus: false });
      break;
  }
}

/** Opens the files among the selected rows, whose arguments it receives; a
 * folder has none. One that fails is reported and the rest continue. */
async function openSelection({ target, arguments: args }: CommandContext) {
  if (!Array.isArray(args)) return commands.unavailable();
  for (const row of args) {
    const uri = object(row)?.uri;
    if (typeof uri !== "string") continue;
    try {
      await documents.open(uri, { target: target.windowTarget });
    } catch (error) {
      await report(`Cannot open ${uris.name(uri)}: ${describe(error)}`);
    }
  }
}

async function openFolder({ target, arguments: args }: CommandContext) {
  const gesture = gestureOf(args);
  if (gesture !== null && gesture !== "click" && gesture !== "enter") return;
  const origin = target.windowTarget;
  const picked = await workspacesPick(origin);
  if (picked === null) return;
  if (((await settings.get(OPEN_IN_NEW_WINDOW)) ?? true) && !(await reusableOrigin(origin, picked))) {
    await windows.open({ roots: [picked] });
    return;
  }
  await workspaces.openFolder(picked, { target: origin });
}

/** Whether the folder can open in the origin window: rootless, or already
 * showing just it, with nothing beyond one clean, empty untitled document.
 * Mirrors `isReusable` in @knot/projects; cross-package import would couple
 * the bundles, so the check lives here. */
async function reusableOrigin(origin: WindowTarget, uri: string): Promise<boolean> {
  const [list, docs] = await Promise.all([windows.list(), documents.list()]);
  const window = list.find((window) => window.target === origin) ?? null;
  if (window === null) return false;
  const own = window.workspace.roots.map((root) => root.uri);
  if (own.length > 0 && (own.length !== 1 || own[0] !== uri)) return false;
  const byId = new Map(docs.map((document) => [document.id, document]));
  const ids: DocumentId[] = [];
  for (const pane of window.panes) {
    for (const tab of pane.tabs) {
      if (tab.document !== null && !ids.includes(tab.document)) ids.push(tab.document);
      nodeDocuments(tab.root, ids);
    }
  }
  const [first, ...rest] = ids;
  if (first === undefined) return true;
  const document = rest.length === 0 ? byId.get(first) : undefined;
  if (document === undefined) return false;
  return document.kind === "untitled" && !document.dirty && (await document.buffer.snapshot()).text.length === 0;
}

function nodeDocuments(node: ViewNodeInfo, ids: DocumentId[]) {
  if (node.document !== null && !ids.includes(node.document)) ids.push(node.document);
  for (const child of node.children) nodeDocuments(child, ids);
}

async function workspacesPick(window: CommandContext["target"]["windowTarget"]): Promise<string | null> {
  const result = await workspaces.pickFolder({ target: window });
  return result.kind === "selected" ? result.uri : null;
}

/** Splits the chain a row's menu names into separate rows, or joins it again. */
async function changeChain({ target, arguments: args }: CommandContext, state: ExplorerState, split: boolean) {
  const named = object(args);
  const id = named?.id;
  const folders = named?.folders;
  if (typeof id !== "string" || typeof folders !== "string" || folders === "") return;
  const chain = folders.split("\n");
  const window = target.windowTarget;
  const set = splitIn(state, window);
  for (const uri of chain) {
    if (split) {
      set.add(uri);
      state.chains.get(window)?.delete(uri);
    } else {
      set.delete(uri);
    }
  }
  await refreshFolder(state, window, parseRowId(id).root, folderOf(chain[0]!));
}

export async function registerCommands(state: ExplorerState) {
  // The view handler of a row command needs the global command of its name,
  // which also serves the call without a row.
  await commands.register(ACTIVATE, async ({ arguments: args }) => {
    const uri = typeof args === "string" ? args : (object(args)?.uri ?? null);
    if (typeof uri === "string") await documents.open(uri);
  }, { palette: false });
  await commands.registerForView(VIEW_ID, ACTIVATE, openRow);
  await commands.register(OPEN_SELECTION, openSelection, { palette: false });
  await commands.register(SPLIT_CHAIN, (ctx) => changeChain(ctx, state, true), { icon: "explorer.compact-folders", palette: false });
  await commands.register(JOIN_CHAIN, (ctx) => changeChain(ctx, state, false), { icon: "explorer.compact-folders", palette: false });
  await commands.register(OPEN_FOLDER, openFolder, {
    icon: "folder.open",
    title: "Open Folder…",
    description: "Choose a folder to show in a new window.",
    palette: false,
  });

  await commands.register(REVEAL_ACTIVE, async (ctx) => {
    // In the explorer itself the resource is the row it would reveal.
    const resource = ctx.target.tool === VIEW_ID ? null : ctx.resource;
    const uri = (resource?.kind === "file" ? resource.uri : null) ?? (await activeFile(ctx.target.windowTarget));
    if (uri === null) return commands.unavailable();
    if (state.view === null) return;
    await state.view.show(ctx.target.windowTarget);
    if (await revealFile(state, ctx.target.windowTarget, uri)) await state.view.focus(ctx.target.windowTarget);
  }, { icon: "explorer.reveal-active", title: "Reveal in Explorer", description: "Select the active file in the explorer." });
  keymaps.bind("alt-f1", REVEAL_ACTIVE);

  await commands.register("explorer.toggle", async ({ target }) => {
    await state.view?.toggle(target.windowTarget);
  }, { title: "Toggle Explorer", keywords: ["file tree"], description: "Show and focus the file explorer, or hide it when focused." });

  await commands.register(TOGGLE_COMPACT, async () => {
    await settings.set(COMPACT_FOLDERS, !((await settings.get(COMPACT_FOLDERS)) ?? true));
  }, { title: "Toggle Compact Folders in Explorer", description: "Show a chain of single-folder folders as one row, or as separate rows." });

  await commands.register(TOGGLE_AUTO_REVEAL, async () => {
    await settings.set(AUTO_REVEAL, !((await settings.get(AUTO_REVEAL)) ?? true));
  }, { title: "Toggle Auto-Reveal Active File in Explorer", description: "Select the active file in the explorer whenever it changes." });

  await commands.register("explorer.toggle-ignored", async () => {
    await settings.set(SHOW_IGNORED, !(await settings.get(SHOW_IGNORED)));
  }, { title: "Toggle Ignored Files in Explorer", description: "Show or hide the files that ignore rules match." });
}
