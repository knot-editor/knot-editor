// Stashes: saving the working changes, and applying, popping, or dropping a saved one.
import { workbench } from "knot";
import { gitLogged } from "./git.js";
import { changed, confirm, fail, nothing, reason, saveAll } from "./operation.js";

/** Asks for an optional message and stashes; `untracked` includes untracked files. */
async function save(repository: string, untracked: boolean) {
  const answer = await workbench.showInput({
    title: untracked ? "Stash Including Untracked" : "Stash",
    placeholder: "Message (optional)",
  });
  if (answer.kind !== "accepted" || !(await saveAll())) return;
  const message = answer.value.trim();
  const args = ["stash", "push", ...(untracked ? ["-u"] : []), ...(message === "" ? [] : ["-m", message])];
  const output = await gitLogged(repository, args, undefined, { GIT_LITERAL_PATHSPECS: "0" });
  if (output.exitCode !== 0) {
    await fail(reason(output.stderr + output.stdout, "git stash failed"));
    return;
  }
  await changed(repository);
  const none = output.stdout.includes("No local changes");
  if (none) await nothing("There are no changes to stash.");
  else await confirm("Stashed.");
}

export const stash = (repository: string) => save(repository, false);
export const stashUntracked = (repository: string) => save(repository, true);

/** Picks a stash; null when there is none or the user cancels. */
async function pick(repository: string, title: string): Promise<string | null> {
  const output = await gitLogged(repository, ["stash", "list", "--format=%gd%x09%gs"]);
  const items = output.stdout
    .split("\n")
    .filter((line) => line !== "")
    .map((line) => {
      const [id = "", subject = ""] = line.split("\t");
      return { id, label: subject, description: id };
    });
  if (items.length === 0) {
    await nothing("There are no stashes.");
    return null;
  }
  const picked = await workbench.showPicker({ title, items });
  return picked.kind === "selected" ? picked.id : null;
}

/** Applies or pops a stash; a conflict keeps the stash, and the conflicts show in status. */
async function restore(repository: string, verb: "apply" | "pop") {
  const id = await pick(repository, verb === "apply" ? "Apply Stash" : "Pop Stash");
  if (id === null) return;
  const output = await gitLogged(repository, ["stash", verb, id]);
  const text = output.stderr + output.stdout;
  await changed(repository);
  if (output.exitCode === 0) {
    await confirm(verb === "apply" ? "Applied." : "Popped.");
  } else if (/CONFLICT/.test(text)) {
    await fail("The stash conflicts with the working tree. Resolve the conflicts; the stash was kept.");
  } else {
    await fail(reason(text, `git stash ${verb} failed`));
  }
}

export const applyStash = (repository: string) => restore(repository, "apply");
export const popStash = (repository: string) => restore(repository, "pop");

/** Drops a stash the user picks, after confirming. */
export async function dropStash(repository: string) {
  const id = await pick(repository, "Drop Stash");
  if (id === null) return;
  const answer = await workbench.showConfirmation({
    title: `Drop ${id}?`,
    message: "The stash will be lost.",
    confirmLabel: "Drop",
  });
  if (answer.kind !== "confirmed") return;
  const output = await gitLogged(repository, ["stash", "drop", id]);
  if (output.exitCode !== 0) await fail(reason(output.stderr + output.stdout, "git stash drop failed"));
  else await changed(repository);
}

/** The choices of the menu's Stash… level. */
export const stashActions: readonly { id: string; label: string; busy: string; run(repository: string): Promise<void> }[] = [
  { id: "stash", label: "Stash", busy: "Stashing…", run: stash },
  { id: "untracked", label: "Stash Including Untracked", busy: "Stashing…", run: stashUntracked },
  { id: "apply", label: "Apply Stash…", busy: "Applying stash…", run: applyStash },
  { id: "pop", label: "Pop Stash…", busy: "Popping stash…", run: popStash },
  { id: "drop", label: "Drop Stash…", busy: "Dropping stash…", run: dropStash },
];
