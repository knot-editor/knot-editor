// The changed files of a repository against HEAD, from Git's two-column
// status collapsed into one HEAD-relative status. `status --porcelain=v2 -z`
// lists tracked entries with an index column X and a worktree column Y, and
// untracked files one by one, up to a limit; ignored files are not listed.
import { uris } from "knot";
import { git, gitWhile, type Output } from "./git.js";
import { repositoriesChanged } from "./operation.js";
import { refIn } from "./ref.js";

export type Status = "added" | "modified" | "deleted" | "renamed" | "untracked" | "conflicted";

/** The status of a tracked entry with the columns `index` and `tree`, or null when it equals HEAD. */
function collapse(index: string, tree: string): Status | null {
  if (index === "A" || index === "C") return tree === "D" ? null : "added";
  if (tree === "A") return "added"; // intent to add
  if (index === "D" || tree === "D") return "deleted";
  if (index === "R") return "renamed";
  if (index === "M" || index === "T" || tree === "M" || tree === "T") return "modified";
  return null;
}

/** The entries of `git status --porcelain=v2 -z`, as relative paths with their status. */
export function parse(output: string): Array<{ path: string; status: Status }> {
  const parts = output.split("\0");
  const found = new Map<string, Status>();
  for (let at = 0; at < parts.length; at += 1) {
    const entry = parts[at] ?? "";
    const fields = entry.split(" ");
    const index = fields[1]?.[0] ?? ".";
    const tree = fields[1]?.[1] ?? ".";
    if (entry.startsWith("? ")) {
      const path = entry.slice(2);
      // Recreated after a staged removal: HEAD has it and the disk differs.
      found.set(path, found.get(path) === "deleted" ? "modified" : "untracked");
    } else if (entry.startsWith("u ")) {
      found.set(fields.slice(10).join(" "), "conflicted");
    } else if (entry.startsWith("1 ")) {
      const status = collapse(index, tree);
      if (status !== null) found.set(fields.slice(8).join(" "), status);
    } else if (entry.startsWith("2 ")) {
      const origin = parts[(at += 1)] ?? "";
      const status = collapse(index, tree);
      if (status === null) continue;
      // Renamed and then removed from disk: the old path is what is gone.
      if (tree === "D") found.set(origin, "deleted");
      else found.set(fields.slice(9).join(" "), status);
    }
  }
  return [...found].map(([path, status]) => ({ path, status }));
}

/** The path HEAD knows the file at `path` by in `git status --porcelain=v2 -z` output: its rename origin, else `path`. */
export function headPathIn(output: string, path: string): string {
  const parts = output.split("\0");
  for (let at = 0; at < parts.length; at += 1) {
    if (!(parts[at] ?? "").startsWith("2 ")) continue;
    const origin = parts[(at += 1)] ?? "";
    if (parts[at - 1]?.split(" ").slice(9).join(" ") === path) return origin;
  }
  return path;
}

type Shared = { readonly current: Promise<Output | null>; next: Promise<Output | null> | null };

/** The status of tracked files being read per repository. */
const reading = new Map<string, Shared>();

function read(repository: string): Promise<Output | null> {
  const current = git(repository, ["status", "--porcelain=v2", "-z", "--untracked-files=no"]);
  const shared: Shared = { current, next: null };
  reading.set(repository, shared);
  const done = () => {
    if (shared.next === null) reading.delete(repository);
  };
  current.then(done, done);
  return current;
}

/**
 * The status of the tracked files of `repository`. Callers that arrive while
 * one is read share the next, since the one running may miss a change made
 * after it started.
 */
function trackedStatus(repository: string): Promise<Output | null> {
  const shared = reading.get(repository);
  if (shared === undefined) return read(repository);
  const next = () => read(repository);
  return (shared.next ??= shared.current.then(next, next));
}

/** The path under which HEAD holds the file at `path`: the origin of a staged rename, else `path`. */
export async function headPath(repository: string, path: string): Promise<string> {
  const result = await trackedStatus(repository);
  return result === null || result.exitCode !== 0 ? path : headPathIn(result.stdout, path);
}

export type Groups = Record<"staged" | "unstaged" | "conflicts" | "untracked", string[]>;

/**
 * The entries of `git status --porcelain=v2 -z` by the list that shows them:
 * those with the index column set are staged, those with the worktree column
 * set unstaged, so a staged file edited again is in both. A renamed entry
 * lists its new path.
 */
export function parseGroups(output: string): Groups {
  const parts = output.split("\0");
  const groups: Groups = { staged: [], unstaged: [], conflicts: [], untracked: [] };
  for (let at = 0; at < parts.length; at += 1) {
    const entry = parts[at] ?? "";
    const fields = entry.split(" ");
    const index = fields[1]?.[0] ?? ".";
    const tree = fields[1]?.[1] ?? ".";
    let path: string;
    if (entry.startsWith("? ")) {
      groups.untracked.push(entry.slice(2));
      continue;
    } else if (entry.startsWith("u ")) {
      groups.conflicts.push(fields.slice(10).join(" "));
      continue;
    } else if (entry.startsWith("1 ")) {
      path = fields.slice(8).join(" ");
    } else if (entry.startsWith("2 ")) {
      path = fields.slice(9).join(" ");
      at += 1; // the old path
    } else {
      continue;
    }
    if (index !== ".") groups.staged.push(path);
    if (tree !== ".") groups.unstaged.push(path);
  }
  return groups;
}

/**
 * Untracked files listed one by one, at most. Past that a repository with a
 * huge untracked folder, such as a dependency folder nobody ignored, would
 * cost more to list and paint than it is worth, so each untracked folder is
 * one entry instead.
 */
export const UNTRACKED_LIMIT = 2000;

const manyUntracked = (stdout: string) => (stdout.match(/(?:^|\0)\? /g) ?? []).length > UNTRACKED_LIMIT;

const action = (label: string, icon: string, command: string, on: Action["on"], extra: Partial<Action> = {}): Action => ({
  label,
  icon,
  command,
  on,
  multiple: true,
  ...extra,
});

type Action = {
  readonly label: string;
  readonly icon: string;
  readonly command: string;
  readonly on: readonly ("group" | "folder" | "file")[];
  readonly menuOnly?: boolean;
  readonly group?: string;
  readonly order?: number;
  readonly showOnHover?: boolean;
  readonly multiple: true;
  readonly role?: "stage" | "unstage";
};

const STAGE = [
  action("Stage", "git.stage", "git.stage", ["folder", "file"], { showOnHover: true, role: "stage" }),
  action("Stage All", "git.stage", "git.stage", ["group"], { showOnHover: true, role: "stage" }),
];
const UNSTAGE = [
  action("Unstage", "git.unstage", "git.unstage", ["folder", "file"], { showOnHover: true, role: "unstage" }),
  action("Unstage All", "git.unstage", "git.unstage", ["group"], { showOnHover: true, role: "unstage" }),
];
const DISCARD = [action("Discard All Changes", "git.discard", "git.discard", ["group", "folder", "file"], { showOnHover: true })];
const DISCARD_WITH_STAGED = [action("Discard Including Staged", "git.discardWithStaged", "git.discardWithStaged", ["group", "folder", "file"], { menuOnly: true })];

/** The groups of the repository, in order; Conflicts is listed only when there are any. */
function groupsOf(repository: string, found: Groups) {
  const urisOf = (paths: string[]) => paths.map((path) => uris.join(repository, path));
  const groups = [
    { id: "staged", label: "Staged", files: urisOf(found.staged), actions: [...UNSTAGE, ...DISCARD_WITH_STAGED] },
    { id: "unstaged", label: "Unstaged", files: urisOf(found.unstaged), actions: [...STAGE, ...DISCARD, ...DISCARD_WITH_STAGED] },
    { id: "conflicts", label: "Conflicts", files: urisOf(found.conflicts), actions: [...STAGE] },
    { id: "untracked", label: "Untracked", files: urisOf(found.untracked), actions: [...STAGE, ...DISCARD] },
  ];
  return groups.filter((group) => group.id !== "conflicts" || group.files.length > 0);
}

const EMPTY = { files: [], groups: groupsOf("file:///", { staged: [], unstaged: [], conflicts: [], untracked: [] }), ref: null };

/** The untracked repositories each repository's status last listed. */
const nested = new Map<string, string>();

/**
 * Reports untracked repositories that appeared or went since the last status.
 * With untracked files listed one by one, only a repository is listed as a
 * folder.
 */
function compareNested(repository: string, untracked: readonly string[]) {
  const now = untracked.filter((path) => path.endsWith("/")).sort().join("\0");
  const before = nested.get(repository);
  nested.set(repository, now);
  if (before !== undefined && before !== now) void repositoriesChanged();
}

/** The status of `repository`: its changed files against HEAD, the groups showing them, and its ref. */
export async function status(repository: string) {
  const base = ["status", "--porcelain=v2", "-z", "--branch"];
  // Tracked changes come first and untracked files last, so a long listing is cut short.
  let result = await gitWhile(repository, [...base, "--untracked-files=all"], manyUntracked);
  const oneByOne = result !== null;
  result ??= await git(repository, [...base, "--untracked-files=normal"]);
  if (result === null || result.exitCode !== 0) return EMPTY;
  const groups = parseGroups(result.stdout);
  if (oneByOne) compareNested(repository, groups.untracked);
  return {
    files: parse(result.stdout).map(({ path, status }) => ({
      file: uris.join(repository, path),
      status,
    })),
    groups: groupsOf(repository, groups),
    ref: refIn(repository, result.stdout),
  };
}
