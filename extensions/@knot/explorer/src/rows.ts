// The explorer's rows: identities, ordering, and the tree items of a folder.
import { homeUri, platform } from "knot";
import type { FileEntry, TreeAction, TreeItem, WorkspaceRoot } from "knot";
import type { Lister } from "./chains.js";
import { followChain, type Chain, type ChainEntry } from "../../../lib/tree/src/compact.js";
import { nameOf, trimmed } from "../../../lib/tree/src/uri.js";

export { nameOf, parentOf, trimmed } from "../../../lib/tree/src/uri.js";

export const VIEW_ID = "builtin.explorer";
export const ACTIVATE = "explorer.activate";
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
export const SPLIT_CHAIN = "explorer.split-chain";
export const JOIN_CHAIN = "explorer.join-chain";

// The native commands on a file's path and location.
const FILE_COPY_PATH = "file.copy-path";
const FILE_COPY_RELATIVE_PATH = "file.copy-relative-path";
const FILE_COPY_NAME = "file.copy-name";
const FILE_REVEAL = "file.reveal";
const TERMINAL_HERE = "terminal.new-here";

/** The name of the platform's file manager action. */
export const REVEAL_LABEL =
  platform === "macos" ? "Reveal in Finder" : platform === "windows" ? "Reveal in File Explorer" : "Reveal in File Manager";

/** What a row's context menu offers: new items in a folder, clipboard and
 * rename and delete for anything but a root, copied paths, and, on a joined
 * row, splitting its chain (or, on the top of a split chain, joining it). */
function menuActions(id: string, uri: string, folder: boolean, root: boolean, chain: ChainChange | null = null): TreeAction[] {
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
  const file = (group: string, label: string, command: string) => action(group, label, command, { uri });
  return [
    ...(folder ? [action("1_new", "New File…", NEW_FILE), action("1_new", "New Folder…", NEW_FOLDER)] : []),
    file("2_reveal", REVEAL_LABEL, FILE_REVEAL),
    ...(folder ? [file("2_reveal", "Open in Terminal", TERMINAL_HERE)] : []),
    ...(chain === null
      ? []
      : [
          action("2_reveal", chain.join ? "Compact Folders" : "Show Folders Separately", chain.join ? JOIN_CHAIN : SPLIT_CHAIN, {
            id,
            folders: chain.folders.join("\n"),
          }),
        ]),
    ...(root ? [] : [action("3_clipboard", "Cut", CUT), action("3_clipboard", "Copy", COPY)]),
    action("3_clipboard", "Paste", PASTE),
    file("4_paths", "Copy Path", FILE_COPY_PATH),
    file("4_paths", "Copy Relative Path", FILE_COPY_RELATIVE_PATH),
    file("4_paths", "Copy File Name", FILE_COPY_NAME),
    ...(root ? [] : [action("5_modify", "Rename…", RENAME), action("5_modify", "Delete…", DELETE)]),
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
      uri,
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
  const name = nameOf(root.uri);
  const id = rowId(root.id, root.uri);
  return {
    id,
    actions: menuActions(id, root.uri, true, true),
    label: name === "" ? root.uri : name,
    description: parentPath(root.uri, homeUri),
    tooltip: displayPath(root.uri),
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

/** The path of a file URI, else the URI. */
/**
 * The folder holding `uri` as a path, with the home folder shown as `~`. The
 * row's label already names the folder itself.
 */
export function parentPath(uri: string, home: string | null): string {
  const path = displayPath(uri).replace(/\/+$/, "");
  const parent = path.slice(0, path.lastIndexOf("/")) || "/";
  if (home === null) return parent;
  const homePath = displayPath(home).replace(/\/+$/, "");
  if (homePath === "") return parent;
  if (parent === homePath) return "~";
  return parent.startsWith(`${homePath}/`) ? `~${parent.slice(homePath.length)}` : parent;
}

export function displayPath(uri: string): string {
  const match = /^file:\/\/[^/]*(\/.*)$/.exec(trimmed(uri));
  if (match === null) return uri;
  try {
    return decodeURIComponent(match[1]!);
  } catch {
    return match[1]!;
  }
}

/**
 * The IDs from `root`'s row down to the row of `uri`, or null when `uri` is not
 * below the root. With `list`, the lister of compact folders, a folder that
 * joins its only child folder has no row of its own, and a folder in a chain
 * resolves to the joined row.
 */
export async function idPath(root: WorkspaceRoot, uri: string, list: Lister | null): Promise<string[] | null> {
  const base = trimmed(root.uri);
  const target = trimmed(uri);
  if (target !== base && !target.startsWith(`${base}/`)) return null;
  const path = [rowId(root.id, root.uri)];
  // The entry of the last folder on the path; the root never joins.
  let entry: ChainEntry | null = null;
  let current = base;
  for (const segment of target.slice(base.length).split("/").filter((part) => part !== "")) {
    const next = `${current}/${segment}`;
    if (list !== null) {
      const entries = await list(current);
      const only = entries.length === 1 && entries[0]!.folder ? entries[0]! : null;
      if (entry?.folder && only !== null) path.pop();
      entry = entries.find((candidate) => candidate.uri === next) ?? { uri: next, name: segment, folder: false };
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
    const base = trimmed(root.uri);
    if (uri !== base && !uri.startsWith(`${base}/`)) continue;
    if (found === null || base.length > trimmed(found.uri).length) found = root;
  }
  return found;
}
