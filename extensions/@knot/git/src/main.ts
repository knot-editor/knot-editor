import { icons, processes, workbench } from "knot";
import type { ContractCallContext } from "knot/contract";
import { vcs } from "@knot/vcs";
import { registerActions, discard, unstageFile } from "./actions.js";
import { blame } from "./blame.js";
import { baseline, textAt } from "./baseline.js";
import { commit, commitMessage, commitOptions } from "./commit.js";
import { isMissingProgram } from "./git.js";
import { commitDetails, log, refs } from "./log.js";
import { registerMenu } from "./menu.js";
import { hunkActions, registerStaging, stageFile } from "./staging.js";
import { status } from "./status.js";
import { repositories, repositoryOf } from "./repositories.js";
import { watch, watchRoot } from "./watch.js";

/** Whether Git runs; without it there is nothing to serve, and the user is told once. */
async function available(): Promise<boolean> {
  try {
    await processes.run({ command: "git", args: ["--version"] });
    return true;
  } catch (error) {
    if (!isMissingProgram(error)) throw error;
    await workbench.showNotice({
      title: "Git",
      message: "Git was not found on the PATH, so the change gutter has no Git baselines.",
      severity: "warning",
    });
    return false;
  }
}

if (await available()) {
  await icons.define("git.stage", { lucide: "plus" });
  await icons.define("git.unstage", { lucide: "minus" });
  await icons.define("git.discard", { lucide: "undo-2" });
  await icons.define("git.discardWithStaged", { lucide: "rotate-ccw" });
  await icons.define("git.stageHunk", { lucide: "plus" });
  await icons.define("git.unstageHunk", { lucide: "check" });
  await registerActions();
  await registerStaging();
  await registerMenu();
  await (await vcs.client()).register({
    id: "git",
    repositories: async (root) => {
      const found = await repositories(root).catch(() => []);
      await Promise.all([...found.map(watch), watchRoot(root, found)]);
      return found;
    },
    repositoryOf: async (directory) => {
      const found = await repositoryOf(directory).catch(() => null);
      if (found !== null) await watch(found);
      return found;
    },
    baseline: ({ repository, file }) => baseline(repository, file).catch(() => null),
    blame: ({ repository, file }) => blame(repository, file).catch(() => null),
    status: (repository) => status(repository).catch(() => ({ files: [], groups: [], ref: null })),
    discard: ({ repository, path }) => discard(repository, path),
    stage: ({ repository, path, text }) => stageFile(repository, path, text),
    unstage: ({ repository, path }) => unstageFile(repository, path),
    commitOptions: () => commitOptions,
    commitMessage: ({ repository, options }) => commitMessage(repository, options),
    commit: ({ repository, message, options }, { window }: ContractCallContext) => commit(repository, message, options, window),
    hunkActions: () => hunkActions,
    refs,
    log,
    commitDetails,
    textAt,
  });
}
