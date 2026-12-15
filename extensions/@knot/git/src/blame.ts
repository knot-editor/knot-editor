// The blame of a file is `git blame --porcelain HEAD`: the lines HEAD holds,
// grouped by the commit that last changed them. Porcelain lists each commit's
// headers once, at its first group, and the full messages come from one
// `git log` over the commits found.
import { git } from "./git.js";
import { headPath } from "./status.js";
import { relative } from "./uri.js";

export type Commit = {
  id: string;
  author: string;
  email: string;
  /** Milliseconds since the epoch. */
  date: number;
  summary: string;
  message: string;
};

/** Lines `start` to `end`, 0-based and end exclusive, last changed by the commit `commit` of `commits`. */
export type Run = { start: number; end: number; commit: string };

export type Blame = { runs: Run[]; commits: Omit<Commit, "message">[] };

/** The runs and commits of `git blame --porcelain` output; adjacent groups of one commit are one run. */
export function parse(output: string): Blame {
  const runs: Run[] = [];
  const commits = new Map<string, Omit<Commit, "message">>();
  let current: Omit<Commit, "message"> | null = null;
  for (const line of output.split("\n")) {
    if (line.startsWith("\t")) continue;
    const group = /^([0-9a-f]{40,64}) \d+ (\d+) (\d+)$/.exec(line);
    if (group !== null) {
      const [, id, final, count] = group as unknown as [string, string, string, string];
      let commit = commits.get(id);
      if (commit === undefined) {
        commit = { id, author: "", email: "", date: 0, summary: "" };
        commits.set(id, commit);
      }
      current = commit;
      const start = Number(final) - 1;
      const end = start + Number(count);
      const last = runs[runs.length - 1];
      if (last !== undefined && last.commit === id && last.end === start) last.end = end;
      else runs.push({ start, end, commit: id });
    } else if (current !== null) {
      if (line.startsWith("author ")) current.author = line.slice("author ".length);
      else if (line.startsWith("author-mail ")) current.email = line.slice("author-mail ".length).replace(/^<|>$/g, "");
      else if (line.startsWith("author-time ")) current.date = Number(line.slice("author-time ".length)) * 1000;
      else if (line.startsWith("summary ")) current.summary = line.slice("summary ".length);
    }
  }
  return { runs, commits: [...commits.values()] };
}

/** The messages of the commits `ids`, by ID, from `git log` records `id`, a newline, and the message. */
export function parseMessages(output: string): Map<string, string> {
  const messages = new Map<string, string>();
  for (const record of output.split("\0")) {
    const cut = record.indexOf("\n");
    if (cut < 0) continue;
    messages.set(record.slice(0, cut).trim(), record.slice(cut + 1).trim());
  }
  return messages;
}

/** The blame of `file` in the HEAD of `repository`, or null when HEAD has no such file. */
export async function blame(
  repository: string,
  file: string,
): Promise<{ runs: Run[]; commits: Commit[] } | null> {
  const path = relative(repository, file);
  if (path === null) return null;
  const run = (name: string) => git(repository, ["blame", "--porcelain", "HEAD", "--", name]);
  let result = await run(path);
  if (result !== null && result.exitCode !== 0) {
    // A staged rename is blamed under its old path.
    const origin = await headPath(repository, path);
    if (origin !== path) result = await run(origin);
  }
  if (result === null || result.exitCode !== 0) return null;
  const found = parse(result.stdout);
  const log =
    found.commits.length === 0
      ? null
      : await git(
          repository,
          ["log", "--no-walk=unsorted", "--stdin", "-z", "--format=%H%n%B"],
          found.commits.map((commit) => `${commit.id}\n`).join(""),
        );
  const messages = log !== null && log.exitCode === 0 ? parseMessages(log.stdout) : new Map<string, string>();
  return {
    runs: found.runs,
    commits: found.commits.map((commit) => ({ ...commit, message: messages.get(commit.id) ?? commit.summary })),
  };
}
