// Operations that talk to remotes. They run without a terminal prompt, show a
// busy label on the ref item while they run, and end with a notice.
import { workbench } from "knot";
import { vcs } from "@knot/vcs";
import { git, gitLogged } from "./git.js";
import { changed, fail, nameInMultiRepo, reason, saveAll } from "./operation.js";

/** Shows `label` on the repository's ref item while `run` runs. */
export async function busy<T>(repository: string, label: string, run: () => Promise<T>): Promise<T> {
  const show = async (text: string | null) => {
    await (await vcs.client()).busy({ backend: "git", repository, label: text }).catch(() => {});
  };
  await show(label);
  try {
    return await run();
  } finally {
    await show(null);
  }
}

const noPrompt = { GIT_TERMINAL_PROMPT: "0" };

/**
 * Runs a remote operation under its busy label, ending with a notice: `done` on success, else Git's failure.
 * `verb` and `past` ("Pushing", "Pushed") are followed by the repository's name in a multi-repo window.
 */
async function remote(repository: string, verb: string, past: string, args: readonly string[], to = "") {
  const name = await nameInMultiRepo(repository);
  const label = `${verb}${name === null ? "" : ` ${name}`}…`;
  const done = `${past}${name === null ? "" : ` ${name}`}${to}.`;
  const output = await busy(repository, label, () => gitLogged(repository, args, undefined, noPrompt));
  if (output.exitCode !== 0) {
    await fail(reason(output.stderr + output.stdout, `git ${args[0]} failed`));
    return;
  }
  await changed(repository);
  await workbench.showNotice({ title: "Git", message: done });
}

/** Fetches every remote, pruning branches deleted there. */
export async function fetch(repository: string) {
  await remote(repository, "Fetching", "Fetched", ["fetch", "--all", "--prune"]);
}

/** Pulls the current branch from its upstream, as the user's `pull.*` configuration says. */
export async function pull(repository: string) {
  if (!(await saveAll())) return;
  await remote(repository, "Pulling", "Pulled", ["pull"]);
}

/** Pushes the current branch; with no upstream, to a remote the user picks when there are several, setting it. */
export async function push(repository: string) {
  if (!(await saveAll())) return;
  const upstream = await git(repository, ["rev-parse", "--abbrev-ref", "@{u}"]);
  if (upstream?.exitCode === 0) {
    await remote(repository, "Pushing", "Pushed", ["push"]);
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
  await remote(repository, "Pushing", "Pushed", ["push", "-u", name, "HEAD"], ` to ${name}`);
}
