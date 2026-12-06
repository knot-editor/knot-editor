// One lock for every operation that changes a repository. While it is held the
// `git.busy` key context is set, which the commands' `when` condition reads, so
// the palette, keys, and controls skip them; a command that gets through anyway
// is refused with a notice.
import { workbench } from "knot";

export const BUSY = "git.busy";

/** The `when` terms of a command that changes a repository. */
export const idle = ["!git.busy"];

let held = false;

/**
 * Runs `run` while holding the lock. When it is already held, raises a "Git is
 * busy" notice and resolves undefined without running it.
 */
export async function exclusive<T>(run: () => Promise<T>): Promise<T | undefined> {
  if (held) {
    await workbench.showNotice({ title: "Git", message: "Git is busy.", severity: "warning" });
    return undefined;
  }
  held = true;
  try {
    await workbench.setKeyContext(BUSY, true);
    return await run();
  } finally {
    held = false;
    await workbench.setKeyContext(BUSY, false).catch(() => {});
  }
}
