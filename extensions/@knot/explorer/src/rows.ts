// The explorer's rows: identities, ordering, and the tree items of a folder.
import { homeUri, uris } from "knot";
import type { FileEntry, TreeAction, TreeItem, WorkspaceRoot } from "knot";
import type { Lister } from "./chains.js";
import { followChain, type Chain, type ChainEntry } from "../../../lib/tree/src/compact.js";

export const VIEW_ID = "builtin.explorer";
export const ACTIVATE = "explorer.activate";
export const OPEN_SELECTION = "explorer.open-selection";
export const REVEAL_ACTIVE = "explorer.reveal-active-file";
export const OPEN_FOLDER = "explorer.open-folder";
export const OPEN_FOLDER_ROW = "explorer.open-folder-row";
export const NEW_FILE = "explorer.new-file";
export const NEW_FOLDER = "explorer.new-folder";
export const RENAME = "explorer.rename";
export const DELETE = "explorer.delete";
export const DELETE_NOW = "explorer.deleteNow";
export const CUT = "explorer.cut";
export const COPY = "explorer.copy";
export const PASTE = "explorer.paste";
export const DROP = "explorer.drop";
export const DROP_FILES = "explorer.dropFiles";
export const SPLIT_CHAIN = "explorer.split-chain";
export const JOIN_CHAIN = "explorer.join-chain";

/** What a row's context menu offers before the resource items: new items in
 * a folder, clipboard and rename and delete for anything but a root, and, on
 * a joined row, splitting its chain (or, on the top of a split chain, joining
 * it). Only cut, copy, and delete take several rows. */
function menuActions(id: string, folder: boolean, root: boolean, chain: ChainChange | null = null): TreeAction[] {
  const action = (
    group: string,
    label: string,
    command: string,
    args: Record<string, string> = { id },
  ): TreeAction => ({
    label,
    command,
    arguments: args,
    menuOnly: true,
    group,
  });
  const multiple = (group: string, label: string, command: string): TreeAction => ({
    ...action(group, label, command),
    multiple: true,
  });
  return [
    ...(folder ? [action("1_new", "New File…", NEW_FILE), action("1_new", "New Folder…", NEW_FOLDER)] : []),
    ...(chain === null
      ? []
      : [
          action("2_reveal", chain.join ? "Compact Folders" : "Show Folders Separately", chain.join ? JOIN_CHAIN : SPLIT_CHAIN, {
            id,
            folders: chain.folders.join("\n"),
          }),
        ]),
    ...(root ? [] : [multiple("3_clipboard", "Cut", CUT), multiple("3_clipboard", "Copy", COPY)]),
    action("3_clipboard", "Paste", PASTE),
    ...(root ? [] : [action("5_modify", "Rename…", RENAME), multiple("5_modify", "Delete…", DELETE)]),
  ];
}

/** The folders of a chain a row's menu can split, or, when `join`, rejoin. */
interface ChainChange {
  readonly folders: readonly string[];
  readonly join: boolean;
}

/**
 * A row is identified by the root it is shown under and its URI, so a folder
 * inside two overlapping roots has independent rows.
 */
export function rowId(root: string, uri: string): string {
  return `${root}|${uri}`;
}

export function parseRowId(id: string): { readonly root: string; readonly uri: string } {
  const split = id.indexOf("|");
  return { root: id.slice(0, split), uri: id.slice(split + 1) };
}

/** Folders before files, then by name ignoring case, with numbers in natural order. */
export function compareEntries(left: FileEntry, right: FileEntry): number {
  if (left.kind !== right.kind) return left.kind === "directory" ? -1 : 1;
  return left.name.localeCompare(right.name, undefined, { numeric: true, sensitivity: "base" });
}

/** The row of `entry`, or, for a folder that starts `chain`, the joined row
 * that stands for the chain's deepest folder. `split` is the chain the user
 * split at this folder, which its menu offers to join again. */
export function entryItem(root: string, entry: FileEntry, chain: Chain | null = null, split: Chain | null = null): TreeItem {
  const directory = entry.kind === "directory";
  const uri = chain?.deepest.uri ?? entry.uri;
  const id = rowId(root, uri);
  return {
    id,
    actions: menuActions(
      id,
      directory,
      false,
      chain !== null
        ? { folders: chain.folders.map((folder) => folder.uri), join: false }
        : split !== null
          ? { folders: split.folders.map((folder) => folder.uri), join: true }
          : null,
    ),
    label: chain?.label ?? entry.name,
    icon: directory ? { folder: entry.name } : { file: entry.name },
    collapsibleState: directory ? "collapsed" : "none",
    muted: entry.ignored,
    draggable: true,
    dropTarget: true,
    resource: { uri, kind: directory ? "folder" : "file" },
    ...(directory ? {} : { command: ACTIVATE, arguments: { uri } }),
  };
}

/** A root's row, expanded, labelled by its folder name and described by its parent folder. */
export function rootItem(root: WorkspaceRoot): TreeItem {
  const name = uris.name(root.uri);
  const id = rowId(root.id, root.uri);
  return {
    id,
    actions: menuActions(id, true, true),
    label: name === "" ? uris.path(root.uri) : name,
    description: parentPath(root.uri, homeUri),
    tooltip: uris.path(root.uri),
    icon: { folder: name },
    collapsibleState: "expanded",
    dropTarget: true,
    resource: { uri: root.uri, kind: "folder" },
  };
}

/** The row of a window without roots. */
export function openFolderItem(): TreeItem {
  return {
    id: OPEN_FOLDER_ROW,
    label: "Open Folder…",
    icon: "folder",
    collapsibleState: "none",
    command: OPEN_FOLDER,
  };
}

/** The folder holding `uri`; a filesystem root stands for itself. */
export const folderOf = (uri: string): string => uris.parent(uri) ?? uris.trim(uri);

/**
 * The folder holding `uri` as a path, with the home folder shown as `~`. The
 * row's label already names the folder itself.
 */
export function parentPath(uri: string, home: string | null): string {
  const parent = folderOf(uri);
  const below = home === null || uris.parent(home) === null ? null : uris.relative(home, parent);
  if (below === null) return uris.path(parent);
  return below === "" ? "~" : `~/${below}`;
}

/**
 * The IDs from `root`'s row down to the row of `uri`, or null when `uri` is not
 * below the root. With `list`, the lister of compact folders, a folder that
 * joins its only child folder has no row of its own, and a folder in a chain
 * resolves to the joined row.
 */
export async function idPath(root: WorkspaceRoot, uri: string, list: Lister | null): Promise<string[] | null> {
  if (!uris.contains(root.uri, uri)) return null;
  const base = uris.trim(root.uri);
  const below: string[] = [];
  for (let folder = uris.trim(uri); folder !== base; folder = folderOf(folder)) below.unshift(folder);
  const path = [rowId(root.id, root.uri)];
  // The entry of the last folder on the path; the root never joins.
  let entry: ChainEntry | null = null;
  let current = base;
  for (const next of below) {
    if (list !== null) {
      const entries = await list(current);
      const only = entries.length === 1 && entries[0]!.folder ? entries[0]! : null;
      if (entry?.folder && only !== null) path.pop();
      entry = entries.find((candidate) => candidate.uri === next) ?? { uri: next, name: uris.name(next), folder: false };
    }
    path.push(rowId(root.id, next));
    current = next;
  }
  if (list !== null && entry?.folder) {
    path[path.length - 1] = rowId(root.id, (await followChain(entry, list)).deepest.uri);
  }
  return path;
}

/** The deepest root containing `uri`. */
export function rootOf(roots: readonly WorkspaceRoot[], uri: string): WorkspaceRoot | null {
  let found: WorkspaceRoot | null = null;
  for (const root of roots) {
    if (!uris.contains(root.uri, uri)) continue;
    if (found === null || uris.trim(root.uri).length > uris.trim(found.uri).length) found = root;
  }
  return found;
}
