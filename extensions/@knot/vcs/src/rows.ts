// The rows of the Changes view and of a commit's files: identities, ordering,
// and the tree items of a repository, a group, and a folder, in the tree and
// list layouts.
import type { JsonValue, TreeAction, TreeItem } from "knot";
import { followChain, type ChainEntry } from "../../../lib/tree/src/compact.js";
import { nameOf, trimmed } from "../../../lib/tree/src/uri.js";
import type { Direction } from "./navigation.js";
import { contains, type Repository } from "./repositories.js";
import { fileDecoration, folderDecoration, type Group, type GroupAction } from "./status.js";

/** The Changes tool window, which holds the tree and the commit panel. */
export const VIEW_ID = "vcs.changes";
/** The embedded tree of the Changes tool window. */
export const TREE_ID = "vcs.changes.tree";
export const SHOW_FILE_CHANGES = "vcs.showFileChanges";
export const SHOW_COMMIT_CHANGES = "vcs.log.showFileChanges";
export const OPEN_FILE = "vcs.changes.openFile";
/** The explorer's command that reveals a row's file there. */
const REVEAL_IN_EXPLORER = "explorer.reveal-active-file";
export const NO_REPOSITORY = "vcs.changes.none";
export const NO_CHANGES = "vcs.changes.clean";
export const LOADING = "vcs.changes.loading";

export { nameOf };

export type Layout = "tree" | "list";

/** What a commit did to a file; `oldFile` is the path it was renamed from. */
export type CommitFile = { readonly file: string; readonly status: "added" | "modified" | "deleted" | "renamed"; readonly oldFile?: string };

/**
 * The files a view lists together. Those of a commit, whose ID is the group's,
 * have its first `parent`, null for a root commit, and its `changes`, by file:
 * their rows show and open what the commit did in place of the status of the
 * working tree.
 */
export type FileGroup = Group & { readonly parent?: string | null; readonly changes?: ReadonlyMap<string, CommitFile> };

/** What a row stands for; the row's ID is its JSON. */
export type RowId =
  | readonly ["repository", backend: string, root: string]
  | readonly ["group", backend: string, root: string, group: string]
  | readonly ["folder", backend: string, root: string, group: string, uri: string]
  | readonly ["file", backend: string, root: string, group: string, uri: string];

export const idOf = (id: RowId): string => JSON.stringify(id);

export function parseId(id: string): RowId | null {
  try {
    const parsed: unknown = JSON.parse(id);
    return Array.isArray(parsed) ? (parsed as unknown as RowId) : null;
  } catch {
    return null;
  }
}

/** The path of `uri` below `root`, decoded, without a trailing slash. */
export function relative(root: string, uri: string): string {
  const base = trimmed(root);
  const path = trimmed(uri).slice(base.length + 1);
  try {
    return decodeURIComponent(path);
  } catch {
    return path;
  }
}

const compare = (left: string, right: string) => left.localeCompare(right, undefined, { numeric: true, sensitivity: "base" });

/** Orders files by their path below `root`, as the list layout shows them. */
const byPath = (root: string) => (left: string, right: string) => compare(relative(root, left), relative(root, right));

/** Orders files as the tree layout shows them from top to bottom: in each folder, its folders first. */
const byFolder = (root: string) => (left: string, right: string) => {
  const [one, other] = [relative(root, left).split("/"), relative(root, right).split("/")];
  const at = one.findIndex((name, index) => name !== other[index]);
  if (at < 0 || other[at] === undefined) return 0;
  const [folder, otherFolder] = [at < one.length - 1, at < other.length - 1];
  if (folder !== otherFolder) return folder ? -1 : 1;
  return compare(one[at]!, other[at]!);
};

/** The files of `group` in the order a layout shows them, without the folders the backend lists as one entry. */
export function fileOrder(repository: Repository, group: Group, layout: Layout): string[] {
  const order = layout === "list" ? byPath(repository.root) : byFolder(repository.root);
  return group.files.filter((uri) => !uri.endsWith("/")).sort(order);
}

/** The files after or before `file` in `group`, nearest first. A file that left the group keeps its place in the order. */
export function filesBeyond(repository: Repository, group: Group, file: string, layout: Layout, direction: Direction): string[] {
  const files = group.files.includes(file) ? group.files : [...group.files, file];
  const order = fileOrder(repository, { ...group, files }, layout);
  const at = order.indexOf(file);
  return direction === "next" ? order.slice(at + 1) : order.slice(0, at).reverse();
}

/** The backend's actions that appear on a row of `on`, run with the repository, group, and path. */
function backendActions(
  actions: readonly GroupAction[],
  on: "group" | "folder" | "file",
  repository: Repository,
  group: Group,
  path: string,
): TreeAction[] {
  return actions
    .filter((action) => action.on.includes(on))
    .map((action) => ({
      label: action.label,
      command: action.command,
      arguments: { repository: repository.root, group: group.id, path },
      ...(action.icon === undefined ? {} : { icon: action.icon }),
      ...(action.menuOnly === undefined ? {} : { menuOnly: action.menuOnly }),
      group: action.group ?? "1_changes",
      ...(action.order === undefined ? {} : { order: action.order }),
      ...(action.showOnHover === undefined ? {} : { showOnHover: action.showOnHover }),
    }));
}

/** The arguments of the command that opens a file's changes. */
export const changesArguments = (repository: Repository, group: string, file: string) => ({
  backend: repository.backend,
  repository: repository.root,
  group,
  file,
});

type RepositoryState = {
  /** The only repository, which heads the groups that follow it instead of collapsing over them. */
  readonly lone: boolean;
  /** Its status is being pulled. */
  readonly loading?: boolean;
  /** The ref label: branch and ahead/behind counts. */
  readonly ref?: string | null;
  /** The label of the operation the backend is running on it. */
  readonly busy?: string | undefined;
};

/**
 * A repository's header, with its ref label as status text, or the label of a
 * running operation beside a spinner. One of several collapses over its
 * groups; a lone one heads the groups that follow it.
 */
export function repositoryItem(repository: Repository, { lone, loading = false, ref = null, busy }: RepositoryState): TreeItem {
  const name = nameOf(repository.root);
  const status = busy ?? (ref === null || ref === "" ? null : `⎇ ${ref}`);
  return {
    id: idOf(["repository", repository.backend, repository.root]),
    label: name === "" ? repository.root : name,
    bold: true,
    header: true,
    collapsibleState: lone ? "none" : "expanded",
    ...(lone ? { selectable: false } : {}),
    ...(status === null ? {} : { statusText: status }),
    ...(loading || busy !== undefined ? { loading: true } : {}),
  };
}

export function groupItem(repository: Repository, group: Group): TreeItem {
  return {
    id: idOf(["group", repository.backend, repository.root, group.id]),
    label: group.label,
    kind: "group",
    groupStyle: "bold",
    selectable: true,
    statusText: String(group.files.length),
    collapsibleState: "expanded",
    actions: backendActions(group.actions, "group", repository, group, repository.root),
  };
}

export const noRepositoryItem = (): TreeItem => ({
  id: NO_REPOSITORY,
  label: "No repository",
  collapsibleState: "none",
  muted: true,
});

/** The row shown in place of a repository's groups until its first status arrives. */
export const loadingItem = (): TreeItem => ({
  id: LOADING,
  label: "Loading changes…",
  collapsibleState: "none",
  muted: true,
  loading: true,
});

export const noChangesItem = (): TreeItem => ({
  id: NO_CHANGES,
  label: "No changes",
  collapsibleState: "none",
  muted: true,
});

/** A file's row: its folder beside the name in the list layout, and a deleted file's name muted and struck through. */
function fileItem(repository: Repository, group: FileGroup, uri: string, folder: string | null, deleted: boolean): TreeItem {
  const name = nameOf(uri);
  const row: TreeItem = {
    id: idOf(["file", repository.backend, repository.root, group.id, uri]),
    label: deleted ? [{ text: name, color: "text.muted", strikethrough: true }] : name,
    icon: { file: name },
    collapsibleState: "none",
    ...(folder === null || folder === "" ? {} : { description: folder }),
    resource: { uri, kind: "file" },
    decorationColor: "badge",
  };
  const change = group.changes?.get(uri);
  if (change !== undefined) {
    const decoration = fileDecoration(change.status);
    const from = change.oldFile === undefined ? "" : ` from ${relative(repository.root, change.oldFile)}`;
    return {
      ...row,
      decoration: { ...decoration, tooltip: `${decoration.tooltip}${from}` },
      command: SHOW_COMMIT_CHANGES,
      arguments: { backend: repository.backend, repository: repository.root, commit: group.id, file: uri, known: { parent: group.parent ?? null, change } },
    };
  }
  return {
    ...row,
    command: SHOW_FILE_CHANGES,
    arguments: changesArguments(repository, group.id, uri),
    actions: [
      ...backendActions(group.actions, "file", repository, group, uri),
      { label: "Show Diff", command: SHOW_FILE_CHANGES, arguments: changesArguments(repository, group.id, uri), menuOnly: true, group: "2_open" },
      { label: "Open File", command: OPEN_FILE, arguments: { uri }, menuOnly: true, group: "2_open" },
      { label: "Reveal in Explorer", command: REVEAL_IN_EXPLORER, menuOnly: true, group: "3_reveal" },
    ],
  };
}

/** A folder row for a chain of folders; `leaf` marks a deepest folder the backend lists as one entry, which has no children. */
function folderItem(repository: Repository, group: FileGroup, folders: readonly ChainEntry[], label: string, leaf: boolean): TreeItem {
  const folder = folders[folders.length - 1]!.uri;
  const changes = [...(group.changes?.values() ?? [])].filter(({ file }) => contains(folder, file));
  return {
    id: idOf(["folder", repository.backend, repository.root, group.id, folder]),
    label,
    icon: { folder: folders[0]!.name },
    collapsibleState: leaf ? "none" : "expanded",
    resource: { uri: folder, kind: "folder" },
    ...(changes.length === 0 ? {} : { decoration: folderDecoration(changes.map(({ status }) => status)) }),
    actions: backendActions(group.actions, "folder", repository, group, folder),
  };
}

/** The entries of `group` directly below the folder `base`, as the folders (true marks one the backend lists as a single entry) and files. */
function entriesBelow(group: Group, base: string) {
  const parent = trimmed(base);
  const folders = new Map<string, boolean>();
  const files: string[] = [];
  for (const uri of group.files) {
    if (!contains(parent, trimmed(uri)) || trimmed(uri) === parent) continue;
    const rest = uri.slice(parent.length + 1);
    const slash = rest.indexOf("/");
    if (slash < 0) {
      files.push(uri);
      continue;
    }
    // A slash only at the end names a folder the backend lists as one entry.
    const folder = `${parent}/${rest.slice(0, slash)}`;
    folders.set(folder, slash === rest.length - 1 && folders.get(folder) !== false);
  }
  return { folders, files };
}

/** The rows of `group` that are directly below the folder `base`: folders first, then files. With `compact`, a folder whose only entry is a folder joins it into one row. */
export async function folderChildren(
  repository: Repository,
  group: FileGroup,
  base: string,
  compact: boolean,
  deleted: ReadonlySet<string> = new Set(),
): Promise<TreeItem[]> {
  const { folders, files } = entriesBelow(group, base);
  const below = async (uri: string): Promise<readonly ChainEntry[]> => {
    const entries = entriesBelow(group, uri);
    return [
      ...[...entries.folders.keys()].map((folder) => ({ uri: folder, name: nameOf(folder), folder: true })),
      ...entries.files.map((file) => ({ uri: file, name: nameOf(file), folder: false })),
    ];
  };
  const rows: TreeItem[] = [];
  for (const [uri] of [...folders].sort(([left], [right]) => compare(nameOf(left), nameOf(right)))) {
    const start = { uri, name: nameOf(uri), folder: true };
    const chain = compact ? await followChain(start, below) : { folders: [start], deepest: start, label: start.name };
    rows.push(folderItem(repository, group, chain.folders, chain.label, (await below(chain.deepest.uri)).length === 0));
  }
  for (const uri of files.sort((left, right) => compare(nameOf(left), nameOf(right)))) {
    rows.push(fileItem(repository, group, uri, null, deleted.has(uri)));
  }
  return rows;
}

/** Every file of `group` as a flat list ordered by path, each with its directory as description. */
export function listChildren(repository: Repository, group: FileGroup, deleted: ReadonlySet<string> = new Set()): TreeItem[] {
  return [...group.files]
    .sort(byPath(repository.root))
    .map((uri) => {
      const path = relative(repository.root, uri);
      const cut = path.lastIndexOf("/");
      return fileItem(repository, group, uri, cut < 0 ? null : path.slice(0, cut), deleted.has(uri));
    });
}

/** The rows below `id` for a layout, or null for an ID that names no parent; `deleted` holds the files whose status is deleted. */
export async function childrenOf(
  id: RowId,
  group: FileGroup | undefined,
  layout: Layout,
  compact: boolean,
  deleted: ReadonlySet<string>,
): Promise<TreeItem[] | null> {
  if (id[0] === "group") {
    if (group === undefined) return [];
    const repository = { backend: id[1], root: id[2] };
    return layout === "list" ? listChildren(repository, group, deleted) : folderChildren(repository, group, repository.root, compact, deleted);
  }
  if (id[0] === "folder") {
    if (group === undefined) return [];
    return folderChildren({ backend: id[1], root: id[2] }, group, id[4], compact, deleted);
  }
  return null;
}

/** The IDs of the rows from the one of `group` down to the one of its file `uri`. */
export async function pathToFile(repository: Repository, group: FileGroup, uri: string, layout: Layout, compact: boolean): Promise<string[]> {
  let parent: RowId = ["group", repository.backend, repository.root, group.id];
  const path = [idOf(parent)];
  while (parent[0] !== "file") {
    const rows: TreeItem[] = (await childrenOf(parent, group, layout, compact, new Set())) ?? [];
    const row = rows.find(({ resource }) => resource != null && (resource.uri === uri || (resource.kind === "folder" && contains(resource.uri, uri))));
    if (row === undefined) break;
    path.push(row.id);
    parent = parseId(row.id)!;
  }
  return path;
}
