// Running a Git command the user started: it is logged, and a failure raises an
// error notice with Show Output. Operations act on the repository of the
// command's `repository` argument; without one, on the window's only
// repository, or on the one the user picks when its roots hold several.
import { commands, documents, windows, workbench } from "knot";
import type { CommandContext } from "knot";
import { vcs } from "@knot/vcs";
import { noteIndex, writingIndex } from "./echo.js";
import { gitLogged, type Output } from "./git.js";
import { ref } from "./ref.js";
import { repositories, repositoryOf } from "./repositories.js";
import { ancestor, trimmed } from "./uri.js";

/** The first line of a failed command's output that says why. */
export function reason(output: string, fallback: string): string {
  const lines = output.split("\n").map((line) => line.trim());
  return (
    lines.find((line) => /^(fatal|error):/.test(line))?.replace(/^(fatal|error): /, "") ??
    lines.find((line) => line !== "") ??
    fallback
  );
}

/** Says what a successful command did. */
export function confirm(message: string) {
  return workbench.showMessage(message);
}

/** Answers a command that had nothing to do. */
export function nothing(message: string) {
  return workbench.showMessage(message);
}

/** Raises an error notice for a failure, with Show Output; `system` also sends it to the system while Knot is inactive. */
export async function fail(message: string, { system = false } = {}) {
  await workbench.showNotice({
    title: "Git",
    message,
    severity: "error",
    system,
    actions: [{ title: "Show Output", command: { name: "vcs.showOutput" } }],
  });
}

/** Saves every modified document, so the repository action sees saved files; raises an error notice and resolves false when a save fails. */
export async function saveAll(): Promise<boolean> {
  if ((await commands.invoke("file.save-all")).kind === "completed") return true;
  await fail("Saving the modified files failed; nothing was done.");
  return false;
}

/**
 * Tells `@knot/vcs` that a command changed `repository`, and resolves once
 * the status, baselines, and ref views show it, so an action's spinner lasts
 * until the change is visible. Called after `git` exits.
 */
export async function changed(repository: string) {
  await noteIndex(repository);
  await report(repository);
}

async function report(repository: string) {
  try {
    await (await vcs.client()).changed({ backend: "git", repository });
  } catch {
    // `@knot/vcs` stopped: the next lookup finds the repository again.
  }
}

/**
 * Runs `git args`, a command that writes the index, through the log, and
 * reports the repository as changed whether it succeeded or not. The watcher's
 * report of the index is skipped, even when it comes before `git` exits.
 */
export async function changeIndex(repository: string, args: readonly string[]): Promise<Output> {
  const output = await writingIndex(repository, () => gitLogged(repository, args));
  await report(repository);
  return output;
}

/** Tells `@knot/vcs` that a repository appeared or went, so it finds them again. */
export async function repositoriesChanged() {
  try {
    await (await vcs.client()).repositoriesChanged({ backend: "git" });
  } catch {
    // `@knot/vcs` stopped: it asks for the repositories when it starts.
  }
}

/**
 * Runs `git args` in `repository` through the log. On failure it raises the
 * error notice and resolves null; `args[0]` names the operation otherwise.
 * On success it confirms with `done`.
 */
export async function perform(repository: string, args: readonly string[], done: string): Promise<Output | null> {
  const output = await gitLogged(repository, args);
  if (output.exitCode === 0) {
    await changed(repository);
    await confirm(done);
    return output;
  }
  await fail(reason(output.stderr + output.stdout, `git ${args[0]} failed`));
  return null;
}

/** The repositories of a window's roots and the one a command acts on by default. */
export type Scope = {
  /** The repositories, trimmed URIs, the current one first when it is among them. */
  readonly repositories: readonly string[];
  /** The focused editor's file's repository, else the first one; null when there is none. */
  readonly current: string | null;
};

/** The `repository` argument of a command, when it has one. */
export function givenRepository(context: CommandContext): string | null {
  const given = (context.arguments as { repository?: unknown } | null)?.repository;
  return typeof given === "string" ? given : null;
}

/** The repositories of the command's window and its current one; the command is unavailable without a window. */
export async function scopeOf(context: CommandContext): Promise<Scope> {
  const window = (await windows.list()).find((candidate) => candidate.target === context.target.windowTarget);
  if (window === undefined) commands.unavailable();
  const found: string[] = [];
  for (const root of window.workspace.roots) {
    for (const uri of await repositories(root.uri).catch(() => [])) {
      if (!found.includes(trimmed(uri))) found.push(trimmed(uri));
    }
  }
  const view = window.statusView === null ? null : windows.findView(window, window.statusView)?.view;
  const document = view?.document == null ? null : await documents.get(view.document);
  const file = document?.resourceUri ?? null;
  const of = file === null ? null : await repositoryOf(ancestor(file, 1)).catch(() => null);
  const current = of ?? found[0] ?? null;
  const ordered = current !== null && found.includes(current) ? [current, ...found.filter((uri) => uri !== current)] : found;
  return { repositories: ordered, current };
}

/** The picker rows of repositories, as `name  branch ↑↓` with the path as detail; the first is highlighted. */
export async function repositoryRows(list: readonly string[]) {
  return Promise.all(
    list.map(async (uri, index) => {
      const shown = await ref(uri).catch(() => null);
      return {
        id: uri,
        label: repositoryName(uri),
        description: shown?.label ?? null,
        detail: decodeURI(trimmed(uri).replace(/^file:\/\//, "")),
        ...(index === 0 ? { selected: true } : {}),
      };
    }),
  );
}

/**
 * The repository a command acts on: its `repository` argument, else the only
 * repository, else the one the user picks from a list titled `title`, the
 * current one first. Null when the user dismisses the list; the command is
 * unavailable when there is no repository.
 */
export async function repositoryFor(context: CommandContext, title: string): Promise<string | null> {
  const given = givenRepository(context);
  if (given !== null) return given;
  const { repositories: list, current } = await scopeOf(context);
  if (list.length > 1) {
    const picked = await workbench.showPicker({ title, items: await repositoryRows(list) });
    return picked.kind === "selected" ? picked.id : null;
  }
  if (current === null) commands.unavailable();
  return current;
}

/** The folder name of a repository root URI. */
export function repositoryName(repository: string): string {
  const path = trimmed(repository);
  return decodeURIComponent(path.slice(path.lastIndexOf("/") + 1));
}

/** The repository's name when a window whose roots cover it has several repositories, else null. */
export async function nameInMultiRepo(repository: string): Promise<string | null> {
  for (const window of await windows.list()) {
    const found = new Set<string>();
    for (const root of window.workspace.roots) {
      for (const uri of await repositories(root.uri).catch(() => [])) found.add(trimmed(uri));
    }
    if (found.size > 1 && found.has(trimmed(repository))) return repositoryName(repository);
  }
  return null;
}
