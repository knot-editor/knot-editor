// The actions of the Changes view and `discard`. Each takes any number of rows
// and acts on the exact files that a row's group lists below its path, so a
// folder or a group header never touches files that belong to another group. It
// runs one `git` call per repository and kind of change.
import { commands, uris, workbench } from "knot";
import type { JsonValue } from "knot";
import { git } from "./git.js";
import { exclusive, idle } from "./lock.js";
import { changeIndex, confirm } from "./operation.js";
import { parseGroups, type Groups } from "./status.js";

/** A row of the Changes view: a file, a folder, or a group's header, whose path is the repository. */
type Row = { readonly repository: string; readonly group: string; readonly path: string };

/** The paths each group lists at or below the rows of that group in `repository`, as Git lists them. */
async function listed(repository: string, rows: readonly Omit<Row, "repository">[]): Promise<Groups> {
  const output = await git(repository, ["status", "--porcelain=v2", "-z", "--untracked-files=all"]);
  const found = parseGroups(output?.exitCode === 0 ? output.stdout : "");
  const inside = (candidate: string, path: string) => {
    const below = uris.relative(repository, path);
    if (below === null || below === "") return true;
    const bare = candidate.replace(/\/+$/, "");
    return bare === below || bare.startsWith(`${below}/`);
  };
  const of = (group: keyof Groups) => {
    const chosen = rows.filter((row) => row.group === group);
    return found[group].filter((candidate) => chosen.some(({ path }) => inside(candidate, path)));
  };
  return { staged: of("staged"), unstaged: of("unstaged"), conflicts: of("conflicts"), untracked: of("untracked") };
}

/** The paths of every group, each once. */
const pathsOf = (found: Groups) => [...new Set(Object.values(found).flat())];

async function run(repository: string, args: readonly string[]) {
  const output = await changeIndex(repository, args);
  if (output.exitCode !== 0) throw new Error(`git ${args[0]} failed`);
}

/** The paths of `paths` that HEAD has. */
async function inHead(repository: string, paths: readonly string[]): Promise<Set<string>> {
  const output = await git(repository, ["ls-tree", "-r", "--name-only", "-z", "HEAD", "--", ...paths]);
  return new Set(output === null ? [] : output.stdout.split("\0"));
}

const stage = (repository: string, paths: readonly string[]) => run(repository, ["add", "-A", "--", ...paths]);
const unstage = (repository: string, paths: readonly string[]) =>
  run(repository, ["restore", "--staged", "--", ...paths]);

/** Restores the paths to HEAD in the index and the working tree; an added file is only unstaged. */
async function restore(repository: string, paths: readonly string[]) {
  const known = await inHead(repository, paths);
  const tracked = paths.filter((path) => known.has(path));
  const added = paths.filter((path) => !known.has(path));
  if (tracked.length > 0) await run(repository, ["restore", "--source=HEAD", "--staged", "--worktree", "--", ...tracked]);
  if (added.length > 0) await unstage(repository, added);
}

/** Restores `path` to HEAD, as `vcs.discardFile` asks. */
export const discard = (repository: string, path: string) =>
  exclusive(repository, "Discarding…", async () => {
    const paths = pathsOf(await listed(repository, [{ group: "staged", path }, { group: "unstaged", path }]));
    if (paths.length > 0) await restore(repository, paths);
  });

/**
 * Resets the index entry of the file at `path` to HEAD, as `vcs.unstageFile`
 * asks. Resolves false when nothing was staged; true also when Git was busy,
 * which the lock has already said.
 */
export const unstageFile = async (repository: string, path: string) =>
  (await exclusive(repository, "Unstaging…", async () => {
    const file = uris.relative(repository, path);
    if (file === null) throw new Error(`${path} is not in the repository ${repository}`);
    const staged = await git(repository, ["diff", "--cached", "--quiet", "--", file]);
    if (staged?.exitCode === 0) return false;
    await unstage(repository, [file]);
    return true;
  })) ?? true;

type Prompt = { readonly title: string; readonly message: string; readonly confirmLabel: string };

/** What a prompt says of the files: `what` names them, and `untracked` of the `count` are untracked. */
type Chosen = { readonly what: string; readonly count: number; readonly untracked: number };

/** The rows a command of the Changes view was given; it is unavailable without any. */
function rowsOf(given: JsonValue | undefined): Row[] {
  const rows = Array.isArray(given) ? (given as Partial<Row>[]) : [];
  const valid = rows.filter(
    (row): row is Row => typeof row?.repository === "string" && typeof row.group === "string" && typeof row.path === "string",
  );
  if (valid.length === 0 || valid.length < rows.length) commands.unavailable();
  return valid;
}

/** Asks before discarding unstaged changes, which deletes the untracked files. */
function discardPrompt({ what, count, untracked }: Chosen): Prompt {
  const message = "This cannot be undone.";
  if (untracked === count) return { title: `Delete ${what}?`, message, confirmLabel: "Delete" };
  const deleted = untracked === 1 ? "1 of them is untracked and will be deleted." : `${untracked} of them are untracked and will be deleted.`;
  return {
    title: `Discard changes of ${what}?`,
    message: untracked === 0 ? message : `${deleted} ${message}`,
    confirmLabel: "Discard",
  };
}

/** Registers `git.stage`, `git.unstage`, `git.discard`, and `git.discardWithStaged`. */
export async function registerActions() {
  const act = (
    name: string,
    { title, description, busy, perform, prompt, past }: {
      title: string;
      description: string;
      busy: string;
      perform: (repository: string, found: Groups) => Promise<void>;
      prompt?: (chosen: Chosen) => Prompt;
      past?: string;
    },
  ) =>
    commands.register(
      name,
      async ({ arguments: given }) => {
        const rows = rowsOf(given);
        const repositories = [...new Set(rows.map(({ repository }) => repository))];
        await exclusive(repositories, busy, async () => {
          const chosen: { repository: string; found: Groups }[] = [];
          for (const repository of repositories) {
            const found = await listed(repository, rows.filter((row) => row.repository === repository));
            if (pathsOf(found).length > 0) chosen.push({ repository, found });
          }
          const paths = chosen.flatMap(({ found }) => pathsOf(found));
          if (paths.length === 0) return;
          const what = paths.length === 1 ? paths[0]!.replace(/\/+$/, "").split("/").pop()! : `${paths.length} files`;
          if (prompt !== undefined) {
            const untracked = chosen.reduce((sum, { found }) => sum + found.untracked.length, 0);
            const answer = await workbench.showConfirmation(prompt({ what, count: paths.length, untracked }));
            if (answer.kind !== "confirmed") return;
          }
          // A repository that fails does not keep the others from changing.
          const failures: unknown[] = [];
          for (const { repository, found } of chosen) {
            await perform(repository, found).catch((error: unknown) => failures.push(error));
          }
          if (failures.length > 0) throw failures[0];
          if (past !== undefined) await confirm(`${past} ${what}.`);
        });
      },
      { title, description, icon: name, palette: false, when: idle },
    );
  return [
    await act("git.stage", {
      title: "Git: Stage",
      description: "Stage the changes of files, folders, or groups.",
      busy: "Staging…",
      perform: (repository, found) => stage(repository, pathsOf(found)),
      past: "Staged",
    }),
    await act("git.unstage", {
      title: "Git: Unstage",
      description: "Unstage the changes of files, folders, or groups.",
      busy: "Unstaging…",
      perform: (repository, found) => unstage(repository, pathsOf(found)),
      past: "Unstaged",
    }),
    await act("git.discard", {
      title: "Git: Discard Changes",
      description: "Discard the unstaged changes of files, folders, or groups, and delete untracked files.",
      busy: "Discarding…",
      perform: async (repository, { unstaged, untracked }) => {
        if (unstaged.length > 0) await run(repository, ["restore", "--", ...unstaged]);
        if (untracked.length > 0) await run(repository, ["clean", "-f", "-d", "--", ...untracked]);
      },
      prompt: discardPrompt,
    }),
    await act("git.discardWithStaged", {
      title: "Git: Discard Including Staged Changes",
      description: "Restore files, folders, or groups to the last commit, in the index and on disk.",
      busy: "Discarding…",
      perform: (repository, found) => restore(repository, pathsOf(found)),
      prompt: ({ what }) => ({
        title: `Discard ${what}?`,
        message: "Staged and unstaged changes are discarded and cannot be recovered.",
        confirmLabel: "Discard",
      }),
    }),
  ];
}
