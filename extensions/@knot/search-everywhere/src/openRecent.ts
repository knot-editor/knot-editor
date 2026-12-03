// Open Recent: every recently active file, most recent first, wherever it
// lives, on two tabs: the files under the window's roots and all of them.
// Files that no longer exist are dropped and forgotten.
import { history, homeUri } from "knot";
import type { PickerRow } from "knot";
import { HISTORY, decoded, existing, parentOf, rootOf } from "./recent.js";
import { rootName, rowFor } from "./rows.js";

export const PROJECT_TAB = { id: "project", label: "This Project" };
export const ALL_TAB = { id: "all", label: "All Projects" };
export const RECENT_TABS = [PROJECT_TAB, ALL_TAB];

const SCHEME = /^[a-z][a-z0-9+.-]*:\/\/[^/]*/i;

/** `directory` with the home directory written as `~`. */
function tilde(directory: string): string {
  if (homeUri === null) return directory;
  const home = decoded(homeUri.replace(SCHEME, "")).replace(/\/+$/, "");
  if (directory === home) return "~";
  return directory.startsWith(`${home}/`) ? `~${directory.slice(home.length)}` : directory;
}

function rowOf(uri: string, roots: readonly string[], labelled: boolean): PickerRow {
  const root = rootOf(roots, uri);
  const name = decoded(uri.slice(uri.lastIndexOf("/") + 1));
  if (root !== undefined) {
    const path = decoded(uri.slice(root.replace(/\/+$/, "").length + 1));
    const row = rowFor({ uri, directory: root, path, name, ranges: [] }, labelled ? rootName(root) : null);
    return { ...row, tabs: [PROJECT_TAB.id, ALL_TAB.id] };
  }
  const directory = tilde(decoded(parentOf(uri).replace(SCHEME, "")));
  const path = directory === "" ? name : `${directory}/${name}`;
  return { ...rowFor({ uri, directory, path, name, ranges: [] }, null), tabs: [ALL_TAB.id] };
}

/** The rows of the recent files that still exist, forgetting the others. */
export async function recentRows(roots: readonly string[]): Promise<PickerRow[]> {
  const recorded = await history.recent(HISTORY);
  const present = await existing(recorded, roots);
  await Promise.all(recorded.filter((uri) => !present.has(uri)).map((uri) => history.forget(HISTORY, uri)));
  return recorded.filter((uri) => present.has(uri)).map((uri) => rowOf(uri, roots, roots.length > 1));
}

/** Empties the list of recent files. */
export async function clearRecent() {
  await history.forget(HISTORY);
}
