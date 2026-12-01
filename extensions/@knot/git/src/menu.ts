// The Git picker the ref item opens, and the commands for branches.
import { commands, workbench } from "knot";
import type { CommandContext } from "knot";
import { branches, type Branches, checkout, deleteBranch, newBranch, renameBranch } from "./branches.js";
import { repositoryFor } from "./operation.js";
import { fetch, pull, push } from "./remotes.js";
import { applyStash, dropStash, popStash, stash, stashMenu, stashUntracked } from "./stash.js";

/** The picker's actions, before the branches. */
const actions: readonly { id: string; label: string; run(repository: string): Promise<void> }[] = [
  { id: "pull", label: "Pull", run: pull },
  { id: "push", label: "Push", run: push },
  { id: "fetch", label: "Fetch", run: fetch },
  { id: "new", label: "New Branch…", run: newBranch },
  { id: "stash", label: "Stash…", run: stashMenu },
];

/** The rows of the local branches, then the remote ones. */
function branchItems({ current, local, remote }: Branches) {
  return [
    ...local.map((name) => ({
      id: `local:${name}`,
      label: name,
      ...(name === current ? { description: "current" } : {}),
    })),
    ...remote.map((name) => ({ id: `remote:${name}`, label: name })),
  ];
}

/** Picks an action or a branch to check out. */
async function menu(repository: string) {
  const found = await branches(repository);
  const { current } = found;
  const picked = await workbench.showPicker({
    title: "Git",
    items: [...actions.map(({ id, label }) => ({ id: `action:${id}`, label })), ...branchItems(found)],
  });
  if (picked.kind !== "selected") return;
  const [kind, ...rest] = picked.id.split(":");
  const name = rest.join(":");
  if (kind === "action") await actions.find((action) => action.id === name)?.run(repository);
  else if (name !== current || kind === "remote") await checkout(repository, name, kind === "remote");
}

/** Registers the Git picker and the branch commands. */
export async function registerMenu() {
  const act = (name: string, title: string, description: string, run: (repository: string) => Promise<void>, keywords: string[] = []) =>
    commands.register(
      name,
      async (context: CommandContext) => run(await repositoryFor(context)),
      { title, description, keywords },
    );
  return [
    await act("git.menu", "Git: Menu", "Show Git actions and branches.", menu),
    await act("git.checkout", "Git: Checkout Branch", "Check out a branch.", async (repository) => {
      const picked = await workbench.showPicker({
        title: "Checkout Branch",
        items: branchItems(await branches(repository)),
      });
      if (picked.kind !== "selected") return;
      const remoteBranch = picked.id.startsWith("remote:");
      await checkout(repository, picked.id.slice(picked.id.indexOf(":") + 1), remoteBranch);
    }, ["switch branch"]),
    await act("git.fetch", "Git: Fetch", "Fetch all remotes.", fetch),
    await act("git.pull", "Git: Pull", "Pull the current branch from its upstream.", pull),
    await act("git.push", "Git: Push", "Push the current branch, setting its upstream if it has none.", push),
    await act("git.newBranch", "Git: New Branch", "Create a branch at HEAD and switch to it.", newBranch),
    await act("git.renameBranch", "Git: Rename Branch", "Rename the current branch.", renameBranch),
    await act("git.stash", "Git: Stash", "Stash the working changes.", stash, ["shelve"]),
    await act("git.stashUntracked", "Git: Stash Including Untracked", "Stash the working changes and untracked files.", stashUntracked),
    await act("git.applyStash", "Git: Apply Stash", "Apply a stash and keep it.", applyStash, ["unshelve"]),
    await act("git.popStash", "Git: Pop Stash", "Apply a stash and drop it.", popStash, ["unshelve"]),
    await act("git.dropStash", "Git: Drop Stash", "Delete a stash.", dropStash),
    await act("git.deleteBranch", "Git: Delete Branch", "Delete a local branch.", deleteBranch),
  ];
}
