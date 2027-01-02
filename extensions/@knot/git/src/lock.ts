// One lock for every operation that changes a repository. While it is held the
// `git.busy` key context is set, which the commands' `when` condition reads, so
// the palette, keys, and controls skip them; a command that gets through anyway
// is refused with a notice. The operation's label shows on its repository
// through `vcs.busy`.
import { workbench } from "knot";
import { vcs } from "@knot/vcs";

export const BUSY = "git.busy";

/** The `when` terms of a command that changes a repository. */
export const idle = ["!git.busy"];

let held = false;

/** Shows `label` on the repository in `@knot/vcs`; null clears it. */
async function report(repository: string, label: string | null) {
  try {
    await (await vcs.client()).busy({ backend: "git", repository, label });
  } catch {
    // Without `@knot/vcs` there is nothing to show it on.
  }
}

/**
 * Runs `run` on one or several repositories while holding the lock, showing
 * `label`, such as "Committing…", on each. When the lock is already held, raises a
 * "Git is busy" notice and resolves undefined without running it.
 */
export async function exclusive<T>(repository: string | readonly string[], label: string, run: () => Promise<T>): Promise<T | undefined> {
  if (held) {
    await workbench.showNotice({ title: "Git", message: "Git is busy.", severity: "warning" });
    return undefined;
  }
  held = true;
  const repositories = typeof repository === "string" ? [repository] : repository;
  try {
    await workbench.setKeyContext(BUSY, true);
    for (const each of repositories) await report(each, label);
    return await run();
  } finally {
    held = false;
    for (const each of repositories) await report(each, null);
    await workbench.setKeyContext(BUSY, false).catch(() => {});
  }
}
