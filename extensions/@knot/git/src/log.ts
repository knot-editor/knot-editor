// The commits of a repository and the refs naming them. A log is `git log` in
// its default order, newest first, which walks only the commits it lists; a
// topological order would walk the whole history first. An unfiltered page
// goes on from the commits the last one left to walk from, so a deep page
// costs as much as the first. A filtered one hides the commits between those
// it lists, so it skips the ones already listed instead.
import { uris } from "knot";
import { git } from "./git.js";
import { reason } from "./operation.js";

export type Ref = {
  /** The full name, such as `refs/heads/main`. */
  readonly id: string;
  readonly name: string;
  readonly kind: "branch" | "remote" | "tag";
  readonly commit: string;
};

/** `head` is the commit checked out, with the ID of its branch or null when detached; null before the first commit. */
export type Refs = { readonly head: { readonly commit: string; readonly ref: string | null } | null; readonly refs: readonly Ref[] };

export type LogCommit = {
  readonly id: string;
  readonly parents: readonly string[];
  readonly author: string;
  readonly email: string;
  /** Milliseconds since the epoch. */
  readonly date: number;
  readonly summary: string;
  /** The followed file, as the commit names it. */
  readonly file?: string;
};

export type LogQuery = {
  readonly repository: string;
  readonly ref?: string;
  readonly file?: string;
  readonly message?: string;
  readonly author?: string;
  readonly cursor?: string;
  readonly count: number;
};

export type LogPage = { readonly commits: readonly LogCommit[]; readonly cursor: string | null };

/** Where a page starts: the commits to walk from, and how many of those listed to skip. */
type Cursor = { readonly from: readonly string[]; readonly skip: number };

const KINDS = [
  ["refs/heads/", "branch"],
  ["refs/remotes/", "remote"],
  ["refs/tags/", "tag"],
] as const;

const REF_FORMAT = "%(HEAD)%00%(refname)%00%(symref)%00%(objecttype)%00%(objectname)%00%(*objecttype)%00%(*objectname)";

/** The refs of `git for-each-ref --format=REF_FORMAT` output that name a commit, and the checked out branch among them. */
export function parseRefs(output: string): { current: Ref | null; refs: Ref[] } {
  const refs: Ref[] = [];
  let current: Ref | null = null;
  for (const line of output.split("\n")) {
    const [head, id = "", symref, type, object = "", peeledType, peeled = ""] = line.split("\0");
    const [prefix, kind] = KINDS.find(([start]) => id.startsWith(start)) ?? [];
    // `origin/HEAD` only repeats the remote's default branch.
    if (prefix === undefined || kind === undefined || (kind === "remote" && symref !== "")) continue;
    const commit = type === "commit" ? object : peeledType === "commit" ? peeled : null;
    if (commit === null) continue;
    const ref = { id, name: id.slice(prefix.length), kind, commit };
    refs.push(ref);
    if (head === "*") current = ref;
  }
  return { current, refs };
}

/** Runs `git`, rejecting when it fails. */
async function run(repository: string, args: readonly string[], stdin?: string): Promise<string> {
  const output = await git(repository, args, stdin);
  if (output === null) throw new Error("The repository is gone");
  if (output.exitCode !== 0) throw new Error(reason(output.stderr, `git ${args[0]} failed`));
  return output.stdout;
}

/** The commit `name` is, or null when there is none. */
async function commitOf(repository: string, name: string): Promise<string | null> {
  const output = await git(repository, ["rev-parse", "--verify", "--quiet", `${name}^{commit}`]);
  return output?.exitCode === 0 ? output.stdout.trim() : null;
}

/** The branches, remote branches, and tags of `repository`, and its HEAD. */
export async function refs(repository: string): Promise<Refs> {
  const output = await run(repository, ["for-each-ref", `--format=${REF_FORMAT}`, ...KINDS.map(([prefix]) => prefix)]);
  const { current, refs } = parseRefs(output);
  if (current !== null) return { head: { commit: current.commit, ref: current.id }, refs };
  const commit = await commitOf(repository, "HEAD");
  return { head: commit === null ? null : { commit, ref: null }, refs };
}

const LOG_FIELDS = ["%H", "%P", "%aN", "%aE", "%at", "%s"];

/**
 * The commits of `git log -z` output with LOG_FIELDS, each ended by a NUL.
 * With `--name-only`, a commit's file follows it, after a newline.
 */
export function parseLog(repository: string, output: string): LogCommit[] {
  const fields = output.split("\0");
  const commits: LogCommit[] = [];
  for (let at = 0; at + LOG_FIELDS.length <= fields.length; ) {
    const [id = "", parents = "", author = "", email = "", time, summary = ""] = fields.slice(at, (at += LOG_FIELDS.length));
    const file = fields[at]?.startsWith("\n") ? fields[at++]!.slice(1) : null;
    commits.push({
      id,
      parents: parents === "" ? [] : parents.split(" "),
      author,
      email,
      date: Number(time) * 1000,
      summary,
      ...(file === null ? {} : { file: uris.join(repository, ...file.split("/")) }),
    });
  }
  return commits;
}

/** The commits left to walk from once `commits` were listed walking from `from`. */
export function pending(from: readonly string[], commits: readonly LogCommit[]): string[] {
  const left = new Set([...from, ...commits.flatMap((commit) => commit.parents)]);
  for (const commit of commits) left.delete(commit.id);
  return [...left];
}

/** The commits a log starts from: `ref`, or HEAD and every ref. */
async function tips(repository: string, ref: string | undefined): Promise<string[]> {
  if (ref !== undefined) {
    const commit = await commitOf(repository, ref);
    if (commit === null) throw new Error(`${ref} is gone`);
    return [commit];
  }
  const found = await refs(repository);
  return [...new Set([...(found.head === null ? [] : [found.head.commit]), ...found.refs.map((each) => each.commit)])];
}

/** One page of the log `query` asks for. */
export async function log(query: LogQuery): Promise<LogPage> {
  const { repository, file, message, author, count } = query;
  const path = file === undefined ? null : uris.relative(repository, file);
  if (file !== undefined && !path) return { commits: [], cursor: null };
  const { from, skip }: Cursor =
    query.cursor === undefined ? { from: await tips(repository, query.ref), skip: 0 } : JSON.parse(query.cursor);
  if (from.length === 0) return { commits: [], cursor: null };
  const args = [
    "log",
    "--stdin",
    "-z",
    `--format=${LOG_FIELDS.join("%x00")}`,
    "--no-show-signature",
    "--fixed-strings",
    "--regexp-ignore-case",
  ];
  if (message !== undefined) args.push(`--grep=${message}`);
  if (author !== undefined) args.push(`--author=${author}`);
  // `--skip` counts commits that did not change the followed file and misses
  // the renames in those it skips, so a file's log is read from its start.
  if (path === null) args.push(`--max-count=${count}`, `--skip=${skip}`);
  else args.push(`--max-count=${skip + count}`, "--follow", "--name-only", "--", path);
  const listed = parseLog(repository, await run(repository, args, from.map((commit) => `${commit}\n`).join("")));
  const commits = path === null ? listed : listed.slice(skip);
  let next: Cursor | null;
  if (message === undefined && author === undefined && path === null) {
    const left = pending(from, commits);
    next = left.length === 0 ? null : { from: left, skip: 0 };
  } else {
    next = commits.length < count ? null : { from, skip: skip + commits.length };
  }
  return { commits, cursor: next === null ? null : JSON.stringify(next) };
}

export type ChangedFile = {
  readonly file: string;
  readonly status: "added" | "modified" | "deleted" | "renamed";
  readonly oldFile?: string;
};

export type CommitDetails = { readonly message: string; readonly parent: string | null; readonly files: readonly ChangedFile[] };

const STATUSES: Readonly<Record<string, ChangedFile["status"]>> = { A: "added", C: "added", D: "deleted", R: "renamed" };

/** The details in `git log -1 -z --name-status` output, with the parents and the message each ended by a NUL. */
export function parseDetails(repository: string, output: string): CommitDetails {
  // Git ends the record with a NUL of its own, and starts the files with a newline.
  const [parents = "", message = "", , ...fields] = output.split("\0");
  const files: ChangedFile[] = [];
  for (let at = 0; at < fields.length; at += 1) {
    const letter = fields[at]!.trim()[0];
    if (letter === undefined) continue;
    const status = STATUSES[letter] ?? "modified";
    const first = uris.join(repository, ...(fields[(at += 1)] ?? "").split("/"));
    // A rename or a copy has the old path before the new one.
    if (letter !== "R" && letter !== "C") files.push({ file: first, status });
    else {
      const file = uris.join(repository, ...(fields[(at += 1)] ?? "").split("/"));
      files.push(status === "renamed" ? { file, status, oldFile: first } : { file, status });
    }
  }
  return { message: message.trimEnd(), parent: parents === "" ? null : parents.split(" ")[0]!, files };
}

/** The message of `commit` and the files it changed against its first parent. */
export async function commitDetails({ repository, commit }: { repository: string; commit: string }): Promise<CommitDetails> {
  const args = [
    "log",
    "-1",
    "-z",
    "--format=%P%x00%B%x00",
    "--no-show-signature",
    "--name-status",
    "--find-renames",
    "--diff-merges=first-parent",
    "--root",
    commit,
  ];
  return parseDetails(repository, await run(repository, args));
}
