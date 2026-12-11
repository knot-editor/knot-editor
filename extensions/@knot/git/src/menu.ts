// The Git picker the ref item opens, and the commands for branches.
import { commands, workbench } from "knot";
import type { CommandContext, PickerItem, PickerLevel } from "knot";
import {
  branches, type Branches, checkout, deleteBranch, deleteNamed, mergeBranch, newBranch, renameBranch, renameNamed,
} from "./branches.js";
import { exclusive, idle } from "./lock.js";
import { givenRepository, repositoryFor, repositoryName, repositoryRows, scopeOf } from "./operation.js";
import { fetch, pull, push } from "./remotes.js";
import { applyStash, dropStash, popStash, stash, stashActions, stashUntracked } from "./stash.js";

/** The ID of the row that opens the stash choices. */
const STASH = "action:stash";

/** The menu's actions, before the branches; Stash… opens a level of its own. */
const actions: readonly { id: string; label: string; busy?: string; run?(repository: string): Promise<void> }[] = [
  { id: "pull", label: "Pull", busy: "Pulling…", run: pull },
  { id: "push", label: "Push", busy: "Pushing…", run: push },
  { id: "fetch", label: "Fetch", busy: "Fetching…", run: fetch },
  { id: "new", label: "New Branch…", busy: "Creating branch…", run: newBranch },
  { id: "stash", label: "Stash…" },
];

/** What can be done to a branch row besides checking it out with Enter. */
const branchActions = [
  { id: "checkout", label: "Checkout", busy: "Checking out…" },
  { id: "rename", label: "Rename…", busy: "Renaming branch…" },
  { id: "delete", label: "Delete", busy: "Deleting branch…" },
  { id: "merge", label: "Merge into Current", busy: "Merging…" },
];

/** The rows of the local branches, the current one first, then the remote ones; `inMenu` adds their sections and actions. */
function branchItems({ current, local, remote }: Branches, inMenu: boolean): PickerItem[] {
  const ordered = [...local.filter((name) => name === current), ...local.filter((name) => name !== current)];
  return [
    ...ordered.map((name) => ({
      id: `local:${name}`,
      label: name,
      ...(inMenu ? { section: "local", actions: name === current ? ["rename"] : ["checkout", "rename", "delete", "merge"] } : {}),
      ...(name === current ? { description: "current" } : {}),
    })),
    ...remote.map((name) => ({
      id: `remote:${name}`,
      label: name,
      ...(inMenu ? { section: "remote", actions: ["checkout", "merge"] } : {}),
    })),
  ];
}

/** One repository's menu: its actions, then its local and remote branches. */
function menuLevel(title: string, found: Branches) {
  return {
    title,
    sections: [
      { id: "actions", label: "Actions" },
      { id: "local", label: "Local Branches" },
      { id: "remote", label: "Remote Branches" },
    ],
    actions: branchActions.map(({ id, label }) => ({ id, label })),
    items: [
      ...actions.map(({ id, label }) => ({
        id: `action:${id}`,
        label,
        section: "actions",
        ...(id === "stash" ? { opens: true } : {}),
      })),
      ...branchItems(found, true),
    ],
  };
}

/**
 * Shows the Git menu of `repository`. A multi-repo window lists its
 * repositories above it, starting in the menu when `repository` was given.
 */
async function menu(repository: string, list: readonly string[], explicit: boolean) {
  const multi = list.length > 1;
  const title = (uri: string) => (multi ? repositoryName(uri) : "Git");
  /** The repository and the rows opened below it, from the IDs opened from the top. */
  const split = (path: readonly string[]): [string, readonly string[]] =>
    multi ? [path[0] ?? repository, path.slice(1)] : [repository, path];
  const onOpen = async (path: readonly string[]): Promise<PickerLevel> => {
    const [target, inner] = split(path);
    if (inner.length > 0) return { title: "Stash", items: stashActions.map(({ id, label }) => ({ id, label })) };
    return menuLevel(title(target), await branches(target));
  };
  const picked = await workbench.showPicker(
    multi
      ? {
          title: "Git",
          items: (await repositoryRows(list)).map((row) => ({ ...row, opens: true })),
          onOpen,
          ...(explicit ? { path: [repository] } : {}),
        }
      : { ...menuLevel(title(repository), await branches(repository)), onOpen },
  );
  if (picked.kind !== "selected" && picked.kind !== "action") return;
  const target = split(picked.path);
  await exclusive(target[0], busyLabel(picked, target[1]), () => dispatch(picked, target));
}

type Picked = Extract<Awaited<ReturnType<typeof workbench.showPicker>>, { kind: "selected" | "action" }>;

/** What the repository shows while what the user picked in the Git menu runs. */
function busyLabel(picked: Picked, inner: readonly string[]): string {
  const [kind, ...rest] = picked.id.split(":");
  if (inner[0] === STASH) return stashActions.find((action) => action.id === picked.id)?.busy ?? "Stashing…";
  if (picked.kind === "action") return branchActions.find((action) => action.id === picked.action)?.busy ?? "Working…";
  if (kind === "action") return actions.find((action) => action.id === rest.join(":"))?.busy ?? "Working…";
  return "Checking out…";
}

/** Runs what the user picked in the Git menu. */
async function dispatch(picked: Picked, [target, inner]: [string, readonly string[]]) {
  const [kind, ...rest] = picked.id.split(":");
  const name = rest.join(":");
  if (inner[0] === STASH) {
    await stashActions.find((action) => action.id === picked.id)?.run(target);
  } else if (picked.kind === "action") {
    const remote = kind === "remote";
    if (picked.action === "checkout") await checkout(target, name, remote);
    else if (picked.action === "rename") await renameNamed(target, name);
    else if (picked.action === "delete") await deleteNamed(target, name);
    else if (picked.action === "merge") await mergeBranch(target, name);
  } else if (kind === "action") {
    await actions.find((action) => action.id === name)?.run?.(target);
  } else if (kind === "remote" || name !== (await branches(target)).current) {
    await checkout(target, name, kind === "remote");
  }
}

/** Registers the Git picker and the branch commands. */
export async function registerMenu() {
  const act = (
    name: string,
    title: string,
    description: string,
    busy: string,
    run: (repository: string) => Promise<void>,
    keywords: string[] = [],
  ) =>
    commands.register(
      name,
      async (context: CommandContext) => {
        const repository = await repositoryFor(context, title.replace(/^Git: /, ""));
        if (repository !== null) await exclusive(repository, busy, () => run(repository));
      },
      { title, description, keywords, when: idle },
    );
  return [
    await commands.register(
      "git.menu",
      async (context: CommandContext) => {
        const { repositories: list, current } = await scopeOf(context);
        const given = givenRepository(context);
        const repository = given ?? current;
        if (repository === null) commands.unavailable();
        await menu(repository, list, given !== null);
      },
      { title: "Git: Menu", description: "Show Git actions and branches.", keywords: [] },
    ),
    await act("git.checkout", "Git: Checkout Branch", "Check out a branch.", "Checking out…", async (repository) => {
      const picked = await workbench.showPicker({
        title: "Checkout Branch",
        items: branchItems(await branches(repository), false),
      });
      if (picked.kind !== "selected") return;
      const remoteBranch = picked.id.startsWith("remote:");
      await checkout(repository, picked.id.slice(picked.id.indexOf(":") + 1), remoteBranch);
    }, ["switch branch"]),
    await act("git.fetch", "Git: Fetch", "Fetch all remotes.", "Fetching…", fetch),
    await act("git.pull", "Git: Pull", "Pull the current branch from its upstream.", "Pulling…", pull),
    await act("git.push", "Git: Push", "Push the current branch, setting its upstream if it has none.", "Pushing…", push),
    await act("git.newBranch", "Git: New Branch", "Create a branch at HEAD and switch to it.", "Creating branch…", newBranch),
    await act("git.renameBranch", "Git: Rename Branch", "Rename the current branch.", "Renaming branch…", renameBranch),
    await act("git.stash", "Git: Stash", "Stash the working changes.", "Stashing…", stash, ["shelve"]),
    await act("git.stashUntracked", "Git: Stash Including Untracked", "Stash the working changes and untracked files.", "Stashing…", stashUntracked),
    await act("git.applyStash", "Git: Apply Stash", "Apply a stash and keep it.", "Applying stash…", applyStash, ["unshelve"]),
    await act("git.popStash", "Git: Pop Stash", "Apply a stash and drop it.", "Popping stash…", popStash, ["unshelve"]),
    await act("git.dropStash", "Git: Drop Stash", "Delete a stash.", "Dropping stash…", dropStash),
    await act("git.deleteBranch", "Git: Delete Branch", "Delete a local branch.", "Deleting branch…", deleteBranch),
  ];
}
