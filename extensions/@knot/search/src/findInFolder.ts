// Find in Folder: from a folder's context menu, a results tab with no query
// that searches the root holding the folder, its files field set to the
// folder's path below that root.
import { commands, workspaces } from "knot";
import type { CommandContext } from "knot";
import { openResults } from "./resultsTab.js";

export const FIND_IN_FOLDER_COMMAND = "search.find-in-folder";

/** The files field that keeps a search of `root` to `folder`: its decoded
 * path below the root with every file under it, or nothing for the root. */
export function folderGlob(root: string, folder: string): string {
  if (folder === root) return "";
  const path = folder.slice(root.length + 1).split("/").map(decodeURIComponent).join("/");
  return `${path}/**`;
}

/** The root among `roots` that holds `folder`. */
export function folderRoot(roots: readonly string[], folder: string): string | undefined {
  return roots.find((uri) => folder === uri || folder.startsWith(`${uri}/`));
}

export async function findInFolder({ target, resource }: CommandContext) {
  if (resource === null || resource.kind === "file") commands.unavailable();
  const workspace = await workspaces.get(target.windowTarget);
  const root = folderRoot((workspace?.roots ?? []).map((candidate) => candidate.uri), resource.uri);
  if (root === undefined) commands.unavailable();
  const search = { query: "", toggled: [], files: folderGlob(root, resource.uri) };
  await openResults(target.windowTarget, [root], search, null);
}
