// Open Recent: every recently active file, most recent first, wherever it
// lives; files that no longer exist are dropped and forgotten.
import { history } from "knot";
import type { PickerRow } from "knot";
import { HISTORY, decoded, existing, parentOf, rootOf } from "./recent.js";
import { rootName, rowFor } from "./rows.js";

function rowOf(uri: string, roots: readonly string[], labelled: boolean): PickerRow {
  const root = rootOf(roots, uri);
  const name = decoded(uri.slice(uri.lastIndexOf("/") + 1));
  if (root !== undefined) {
    const path = decoded(uri.slice(root.replace(/\/+$/, "").length + 1));
    return rowFor({ uri, directory: root, path, name, ranges: [] }, labelled ? rootName(root) : null);
  }
  const directory = decoded(parentOf(uri).replace(/^[a-z][a-z0-9+.-]*:\/\/[^/]*/i, ""));
  return { id: uri, label: name, description: directory === "" ? null : directory };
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
