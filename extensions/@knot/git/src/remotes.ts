// Operations that talk to remotes. They run without a terminal prompt, show a
// busy label on the ref item while they run, and end with a notice.
import { workbench } from "knot";
import { vcs } from "@knot/vcs";
import { gitLogged } from "./git.js";
import { fail, reason } from "./operation.js";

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

/** Fetches every remote, pruning branches deleted there. */
export async function fetch(repository: string) {
  const output = await busy(repository, "Fetching…", () =>
    gitLogged(repository, ["fetch", "--all", "--prune"], undefined, { GIT_TERMINAL_PROMPT: "0" }),
  );
  if (output.exitCode !== 0) {
    await fail(reason(output.stderr + output.stdout, "git fetch failed"));
    return;
  }
  await workbench.showNotice({ title: "Git", message: "Fetched." });
}
