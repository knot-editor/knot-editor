// Branches: listing them, checking one out, and creating, renaming, and
// deleting local ones.
import { workbench } from "knot";
import { git, gitLogged } from "./git.js";
import { changed, confirm, fail, nothing, perform, reason, saveAll } from "./operation.js";

export type Branches = {
  /** The checked out branch, or null when HEAD is detached. */
  readonly current: string | null;
  readonly local: readonly string[];
  /** Remote-tracking branches as `remote/name`. */
  readonly remote: readonly string[];
};

/** The branches of `repository`. */
export async function branches(repository: string): Promise<Branches> {
  const output = await git(repository, [
    "for-each-ref",
    "--format=%(HEAD)\t%(refname)",
    "refs/heads",
    "refs/remotes",
  ]);
  const local: string[] = [];
  const remote: string[] = [];
  let current: string | null = null;
  for (const line of output?.exitCode === 0 ? output.stdout.split("\n") : []) {
    const [head = "", name = ""] = line.split("\t");
    if (name.startsWith("refs/heads/")) {
      local.push(name.slice("refs/heads/".length));
      if (head === "*") current = local[local.length - 1]!;
    } else if (name.startsWith("refs/remotes/") && !name.endsWith("/HEAD")) {
      remote.push(name.slice("refs/remotes/".length));
    }
  }
  return { current, local, remote };
}

/** Checks out a local branch, or a remote one by its local namesake or a new tracking branch. */
export async function checkout(repository: string, name: string, remote: boolean) {
  if (!(await saveAll())) return;
  if (!remote) {
    await perform(repository, ["switch", name], `Switched to ${name}.`);
    return;
  }
  const local = name.slice(name.indexOf("/") + 1);
  const { local: existing } = await branches(repository);
  if (existing.includes(local)) await perform(repository, ["switch", local], `Switched to ${local}.`);
  else await perform(repository, ["switch", "--track", name], `Switched to new branch ${local}.`);
}

/** Why `name` cannot be a branch name, or null. */
async function invalid(repository: string, name: string): Promise<string | null> {
  if (name === "") return "Enter a branch name.";
  const output = await git(repository, ["check-ref-format", "--branch", name]);
  return output !== null && output.exitCode === 0 ? null : `"${name}" is not a valid branch name.`;
}

/** Asks for a branch name; null when the user cancels. */
async function askName(repository: string, title: string, value = ""): Promise<string | null> {
  const answer = await workbench.showInput({
    title,
    value,
    onChange: (text) => invalid(repository, text.trim()).then((message) => message ?? null),
  });
  return answer.kind === "accepted" ? answer.value.trim() : null;
}

/** Creates a branch at HEAD and switches to it. */
export async function newBranch(repository: string) {
  const name = await askName(repository, "New Branch");
  if (name !== null && (await invalid(repository, name)) === null) await perform(repository, ["switch", "-c", name], `Created and switched to ${name}.`);
}

/** Renames the current branch. */
export async function renameBranch(repository: string) {
  const { current } = await branches(repository);
  if (current === null) {
    await nothing("HEAD is detached, so there is no branch to rename.");
    return;
  }
  await renameNamed(repository, current);
}

/** Asks for a new name for the local branch `from` and renames it. */
export async function renameNamed(repository: string, from: string) {
  const name = await askName(repository, "Rename Branch", from);
  if (name !== null && name !== from && (await invalid(repository, name)) === null) {
    await perform(repository, ["branch", "-m", from, name], `Renamed ${from} to ${name}.`);
  }
}

/** Deletes a local branch other than the current one that the user picks. */
export async function deleteBranch(repository: string) {
  const { current, local } = await branches(repository);
  const others = local.filter((name) => name !== current);
  if (others.length === 0) {
    await nothing("There is no other local branch to delete.");
    return;
  }
  const picked = await workbench.showPicker({
    title: "Delete Branch",
    items: others.map((name) => ({ id: name, label: name })),
  });
  if (picked.kind === "selected") await deleteNamed(repository, picked.id);
}

/** Deletes the local branch `name`, forcing it only when the user confirms. */
export async function deleteNamed(repository: string, name: string) {
  const output = await gitLogged(repository, ["branch", "-d", name]);
  if (output.exitCode === 0) {
    await changed(repository);
    await confirm(`Deleted ${name}.`);
    return;
  }
  const why = reason(output.stderr + output.stdout, "git branch failed");
  if (!/not fully merged/.test(output.stderr + output.stdout)) {
    await fail(why);
    return;
  }
  const answer = await workbench.showConfirmation({
    title: `Delete ${name}?`,
    message: `${name} is not fully merged. Its unmerged commits may be lost.`,
    confirmLabel: "Delete",
  });
  if (answer.kind === "confirmed") await perform(repository, ["branch", "-D", name], `Deleted ${name}.`);
}

/** Merges `name`, a local or remote branch, into the current one; conflicts stay in the working tree. */
export async function mergeBranch(repository: string, name: string) {
  if (!(await saveAll())) return;
  const output = await gitLogged(repository, ["merge", name]);
  await changed(repository);
  const text = output.stderr + output.stdout;
  if (output.exitCode === 0) await confirm(`Merged ${name}.`);
  else if (/CONFLICT/.test(text)) await fail(`Merging ${name} conflicts. Resolve the conflicts in the changes view.`);
  else await fail(reason(text, "git merge failed"));
}
