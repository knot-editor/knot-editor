// Running a Git command the user started: it is logged, and a failure raises an
// error notice with Show Output. Operations act on the repository of the
// command's `repository` argument, else of the window's focused editor's file,
// else of its first root.
import { commands, documents, windows, workbench } from "knot";
import type { CommandContext } from "knot";
import { gitLogged, type Output } from "./git.js";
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

/** Raises an error notice for a failure, with Show Output. */
export async function fail(message: string) {
  await workbench.showNotice({
    title: "Git",
    message,
    severity: "error",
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
 * Runs `git args` in `repository` through the log. On failure it raises the
 * error notice and resolves null; `args[0]` names the operation otherwise.
 */
export async function perform(repository: string, args: readonly string[]): Promise<Output | null> {
  const output = await gitLogged(repository, args);
  if (output.exitCode === 0) return output;
  await fail(reason(output.stderr + output.stdout, `git ${args[0]} failed`));
  return null;
}

/** The repository a command acts on; the command is unavailable when there is none. */
export async function repositoryFor(context: CommandContext): Promise<string> {
  const given = (context.arguments as { repository?: unknown } | null)?.repository;
  if (typeof given === "string") return given;
  const window = (await windows.list()).find((candidate) => candidate.target === context.target.windowTarget);
  if (window === undefined) commands.unavailable();
  const view = window.statusView === null ? null : windows.findView(window, window.statusView)?.view;
  const document = view?.document == null ? null : await documents.get(view.document);
  const file = document?.resourceUri ?? null;
  if (file !== null) {
    const found = await repositoryOf(ancestor(file, 1)).catch(() => null);
    if (found !== null) return found;
  }
  const root = window.workspace.roots[0]?.uri;
  const first = root === undefined ? undefined : (await repositories(root).catch(() => []))[0];
  if (first === undefined) commands.unavailable();
  return first;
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
