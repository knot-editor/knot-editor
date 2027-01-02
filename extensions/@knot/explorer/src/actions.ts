// New File, New Folder, Rename, and Delete: inline editing on the row they
// act on, then the file operation, then the tree follows.
import { commands, documents, errorCode, files, keymaps, platform, uris, workbench, workspaces } from "knot";
import type { CommandContext, JsonValue, WindowTarget, WorkspaceRoot } from "knot";
import { withoutNested } from "../../../lib/tree/src/nested.js";
import { pathSegments, renameSelection } from "./names.js";
import { chainLister } from "./chains.js";
import { activeFile, revealFile } from "./reveal.js";
import {
  DELETE,
  DELETE_NOW,
  idPath,
  NEW_FILE,
  NEW_FOLDER,
  folderOf,
  parseRowId,
  RENAME,
  rootOf,
  rowId,
  VIEW_ID,
} from "./rows.js";
import type { ExplorerState } from "./state.js";
import { refreshFolder } from "./watch.js";

/** How often an edit waits for its row to load before giving up. */
const ATTEMPTS = 20;

export function object(value: JsonValue): Record<string, JsonValue> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, JsonValue>)
    : null;
}

function idArgument(value: JsonValue): string | null {
  const id = object(value)?.id;
  return typeof id === "string" ? id : null;
}

export async function report(message: string) {
  await workbench.showNotice({ title: "Explorer", message, severity: "warning" });
}

export function describe(error: unknown): string {
  const code = errorCode(error);
  return typeof code === "string" ? code : String(error);
}

/** The roots of `window`. */
export async function rootsOf(window: WindowTarget) {
  return (await workspaces.get(window))?.roots ?? [];
}

/** The row a command acts on: the one it names, else the selected one, else
 * the row of the command's resource, else the row of the active file.
 * Unavailable when several are selected, in any tree. */
export async function rowFor(state: ExplorerState, ctx: CommandContext, selected: boolean): Promise<string | null> {
  const named = idArgument(ctx.arguments);
  if (named !== null) return named;
  if (selected) {
    const { ids } = await workbench.treeSelection(ctx.target);
    if (ids.length > 1) return commands.unavailable();
    if (ids.length === 1) return ids[0]!;
  }
  if (ctx.resource === null && ctx.resources.length > 0) return commands.unavailable();
  const window = ctx.target.windowTarget;
  const uri = ctx.resource?.uri ?? (await activeFile(window));
  const root = uri === null ? null : rootOf(await rootsOf(window), uri);
  const path = root === null || uri === null ? null : await idPath(root, uri, await chainLister(state, window));
  return path === null ? null : path[path.length - 1]!;
}

/** The root a row is shown under, and its URI. */
export type Row = ReturnType<typeof parseRowId>;

/** The rows a command that takes several acts on: the ones its array of
 * arguments names, else the selected ones, else the one of `rowFor`. */
export async function rowsFor(state: ExplorerState, ctx: CommandContext, selected: boolean): Promise<Row[]> {
  if (Array.isArray(ctx.arguments)) {
    return ctx.arguments.map(idArgument).filter((id) => id !== null).map(parseRowId);
  }
  if (selected && ctx.arguments === null) {
    const { ids } = await workbench.treeSelection(ctx.target);
    if (ids.length > 0) return ids.map(parseRowId);
  }
  const id = await rowFor(state, ctx, selected);
  return id === null ? [] : [parseRowId(id)];
}

/** Whether the row is one of `roots`. */
function isRoot(roots: readonly WorkspaceRoot[], { root, uri }: Row): boolean {
  return roots.some((candidate) => candidate.id === root && uris.trim(candidate.uri) === uris.trim(uri));
}

/** Run an edit once the row it needs is loaded, showing the explorer first. */
async function whenLoaded<T>(
  state: ExplorerState,
  window: WindowTarget,
  uri: string,
  attempt: () => Promise<T>,
): Promise<T> {
  await state.view?.show(window);
  for (let tries = 1; ; tries++) {
    try {
      return await attempt();
    } catch (error) {
      if (errorCode(error) !== "TreeItemNotFound" || tries >= ATTEMPTS) throw error;
      await revealFile(state, window, uri);
      await files.stat(uri);
    }
  }
}

/** Reload `folder` under `root` and select `uri` in it. */
export async function showCreated(state: ExplorerState, window: WindowTarget, root: string, folder: string, uri: string) {
  await refreshFolder(state, window, root, folder);
  await revealFile(state, window, uri);
}

async function create(state: ExplorerState, ctx: CommandContext, directory: boolean, selected: boolean) {
  const window = ctx.target.windowTarget;
  const roots = await rootsOf(window);
  let id = await rowFor(state, ctx, selected);
  if (id === null) {
    const [first] = roots;
    if (first === undefined) return report("Open a folder first");
    id = rowId(first.id, first.uri);
  }
  const { root, uri: row } = parseRowId(id);
  // A file's new sibling goes beside it.
  const parentUri = (await files.stat(row))?.kind === "file" ? folderOf(row) : row;
  const parent = rowId(root, parentUri);
  const taken = async (name: string) => {
    const path = pathSegments(name);
    if ("problem" in path) return path.problem;
    return (await files.stat(uris.join(parentUri, path.segments.join("/")))) === null ? null : `${name} already exists here`;
  };
  const result = await whenLoaded(state, window, parentUri, () =>
    state.view!.editNewItem(parent, {
      icon: directory ? "folder" : "file",
      validate: (value) => (value === "" ? null : taken(value)),
    }),
  );
  if (result.kind !== "accepted") return;
  const path = pathSegments(result.value);
  if ("problem" in path) return;
  const uri = uris.join(parentUri, path.segments.join("/"));
  try {
    if (directory) await files.createDirectory(uri);
    else await files.createFile(uri);
  } catch (error) {
    return report(`Cannot create ${result.value}: ${describe(error)}`);
  }
  await showCreated(state, window, root, parentUri, uri);
  if (!directory) await documents.open(uri, { target: window });
}

async function rename(state: ExplorerState, ctx: CommandContext, selected: boolean) {
  const window = ctx.target.windowTarget;
  const id = await rowFor(state, ctx, selected);
  if (id === null || isRoot(await rootsOf(window), parseRowId(id))) return commands.unavailable();
  const { root, uri } = parseRowId(id);
  const stat = await files.stat(uri);
  if (stat === null) return report(`${uris.name(uri)} no longer exists`);
  const name = uris.name(uri);
  const directory = folderOf(uri);
  const problem = async (value: string) => {
    if (value === name) return null;
    if (value === "") return "A name must be provided";
    if (value.includes("/")) return "A name cannot contain a slash";
    if (value === "." || value === "..") return "A name cannot be . or ..";
    // A change of case alone names the same entry on a case-folding disk.
    if (value.toLowerCase() === name.toLowerCase()) return null;
    return (await files.stat(uris.join(directory, value))) === null ? null : `${value} already exists here`;
  };
  const result = await whenLoaded(state, window, uri, () =>
    state.view!.editLabel(id, {
      value: name,
      selection: renameSelection(name, stat.kind === "directory"),
      validate: problem,
    }),
  );
  if (result.kind !== "accepted" || result.value === name) return;
  const target = uris.join(directory, result.value);
  try {
    await files.rename(uri, target);
  } catch (error) {
    return report(`Cannot rename ${name}: ${describe(error)}`);
  }
  await showCreated(state, window, root, directory, target);
}

async function remove(state: ExplorerState, ctx: CommandContext, selected: boolean, confirm: boolean) {
  const window = ctx.target.windowTarget;
  const rows = await rowsFor(state, ctx, selected);
  const roots = await rootsOf(window);
  if (rows.length === 0 || rows.some((row) => isRoot(roots, row))) return commands.unavailable();
  const found: { readonly row: Row; readonly folder: boolean }[] = [];
  for (const row of withoutNested(rows, ({ uri }) => uri)) {
    const stat = await files.stat(row.uri);
    if (stat === null) await report(`${uris.name(row.uri)} no longer exists`);
    else found.push({ row, folder: stat.kind === "directory" });
  }
  if (found.length === 0) return;
  if (confirm) {
    const folder = found.some((entry) => entry.folder);
    const name = uris.name(found[0]!.row.uri);
    const answer = await workbench.showConfirmation(
      found.length === 1
        ? {
            title: `Delete ${name}?`,
            message: folder ? `${name} and everything in it will move to the Trash.` : `${name} will move to the Trash.`,
            confirmLabel: "Move to Trash",
          }
        : {
            title: `Delete ${found.length} items?`,
            message: folder
              ? "The selected items and everything in them will move to the Trash."
              : "The selected files will move to the Trash.",
            confirmLabel: "Move to Trash",
          },
    );
    if (answer.kind !== "confirmed") return;
  }
  // By row ID, each folder that lost an entry.
  const changed = new Map<string, Row>();
  for (const { row } of found) {
    try {
      await files.delete(row.uri);
    } catch (error) {
      await report(`Cannot delete ${uris.name(row.uri)}: ${describe(error)}`);
      continue;
    }
    const folder = folderOf(row.uri);
    changed.set(rowId(row.root, folder), { root: row.root, uri: folder });
  }
  for (const { root, uri } of changed.values()) await refreshFolder(state, window, root, uri);
}

export async function registerActions(state: ExplorerState) {
  const ICONS: Record<string, string> = { [NEW_FILE]: "file.new", [NEW_FOLDER]: "folder.new", [RENAME]: "edit.rename", [DELETE]: "edit.delete", [DELETE_NOW]: "edit.delete" };
  const definitions: [string, string, string, (ctx: CommandContext, selected: boolean) => Promise<void>][] = [
    [NEW_FILE, "New File…", "Create a file in the selected folder of the explorer.", (ctx, selected) => create(state, ctx, false, selected)],
    [NEW_FOLDER, "New Folder…", "Create a folder in the selected folder of the explorer.", (ctx, selected) => create(state, ctx, true, selected)],
    [RENAME, "Rename…", "Rename the selected file or folder of the explorer.", (ctx, selected) => rename(state, ctx, selected)],
    [DELETE, "Delete…", "Move the selected files and folders of the explorer to the Trash.", (ctx, selected) => remove(state, ctx, selected, true)],
    [DELETE_NOW, "Delete Without Confirmation", "Move the selected files and folders of the explorer to the Trash without asking first.", (ctx, selected) => remove(state, ctx, selected, false)],
  ];
  for (const [name, title, description, run] of definitions) {
    // The global handler serves the palette, acting on the active file; the
    // view's handler acts on the selected row.
    await commands.register(name, (ctx) => run(ctx, false), { title, description, icon: ICONS[name]! });
    await commands.registerForView(VIEW_ID, name, (ctx) => run(ctx, true));
  }
  keymaps.bind("f2", RENAME, { view: VIEW_ID });
  keymaps.bind("delete", DELETE, { view: VIEW_ID });
  keymaps.bind("shift-delete", DELETE_NOW, { view: VIEW_ID });
  if (platform === "macos") {
    keymaps.bind("cmd-backspace", DELETE, { view: VIEW_ID });
    keymaps.bind("cmd-shift-backspace", DELETE_NOW, { view: VIEW_ID });
  }
}
