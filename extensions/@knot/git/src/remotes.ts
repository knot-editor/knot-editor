// Operations that talk to remotes. They run without a terminal prompt and end
// with a notice.
import { workbench } from "knot";
import { git, gitLogged } from "./git.js";
import { changed, confirm, fail, nameInMultiRepo, reason, saveAll } from "./operation.js";

const noPrompt = { GIT_TERMINAL_PROMPT: "0" };

/**
 * Runs a remote operation, ending with a notice: `done` on success, else Git's failure.
 * `past` ("Pushed") is followed by the repository's name in a multi-repo window.
 */
async function remote(repository: string, past: string, args: readonly string[], to = "") {
  const name = await nameInMultiRepo(repository);
  const done = `${past}${name === null ? "" : ` ${name}`}${to}.`;
  const output = await gitLogged(repository, args, undefined, noPrompt);
  if (output.exitCode !== 0) {
    await fail(reason(output.stderr + output.stdout, `git ${args[0]} failed`), { system: true });
    return;
  }
  await changed(repository);
  await confirm(done);
}

const commits = (count: number) => `${count} commit${count === 1 ? "" : "s"}`;

/**
 * Writes the commits `revisions` selects, with their stat, to the output and
 * returns how many there are; nothing is written when there are none.
 */
export async function outgoing(repository: string, revisions: readonly string[]): Promise<number> {
  const counted = await git(repository, ["rev-list", "--count", ...revisions]);
  const count = Number(counted?.stdout.trim());
  if (!(count > 0)) return 0;
  await gitLogged(repository, ["log", "--oneline", "--stat", ...revisions]);
  return count;
}

/** Fetches every remote, pruning branches deleted there. */
export async function fetch(repository: string) {
  await remote(repository, "Fetched", ["fetch", "--all", "--prune"]);
}

/** Pulls the current branch from its upstream, as the user's `pull.*` configuration says. */
export async function pull(repository: string) {
  if (!(await saveAll())) return;
  await remote(repository, "Pulled", ["pull"]);
}

/** Pushes the current branch; with no upstream, to a remote the user picks when there are several, setting it. */
export async function push(repository: string) {
  if (!(await saveAll())) return;
  const upstream = await git(repository, ["rev-parse", "--abbrev-ref", "@{u}"]);
  if (upstream?.exitCode === 0) {
    const count = await outgoing(repository, ["@{u}..HEAD"]);
    if (count === 0) {
      await confirm("Nothing to push.");
      return;
    }
    await remote(repository, "Pushed", ["push"], ` (${commits(count)})`);
    return;
  }
  const listed = await git(repository, ["remote"]);
  const remotes = (listed?.stdout ?? "").split("\n").filter((name) => name !== "");
  let name = remotes[0];
  if (name === undefined) {
    await fail("There is no remote to push to.");
    return;
  }
  if (remotes.length > 1) {
    const named = await nameInMultiRepo(repository);
    const picked = await workbench.showPicker({
      title: named === null ? "Push to Remote" : `Push ${named} to Remote`,
      items: remotes.map((id) => ({ id, label: id })),
    });
    if (picked.kind !== "selected") return;
    name = picked.id;
  }
  const count = await outgoing(repository, ["HEAD", "--not", `--remotes=${name}`]);
  await remote(repository, "Pushed", ["push", "-u", name, "HEAD"], ` to ${name} (${commits(count)})`);
}
