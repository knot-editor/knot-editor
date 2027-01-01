// Open Recent: every recently active file, most recent first, wherever it
// lives, on two tabs: the files under the window's roots and all of them.
// Files that no longer exist are dropped and forgotten.
import { errorCode, history, homeUri, uris } from "knot";
import type { PickerRow } from "knot";
import { HISTORY, existing, rootOf } from "./recent.js";
import { rowFor } from "./rows.js";

export const PROJECT_TAB = { id: "project", label: "This Project" };
export const ALL_TAB = { id: "all", label: "All Projects" };
export const RECENT_TABS = [PROJECT_TAB, ALL_TAB];

/** The path of the directory `uri`, with the home directory written as `~`. */
function readable(uri: string): string {
  const below = homeUri === null ? null : uris.relative(homeUri, uri);
  if (below === null) return uris.path(uri);
  return below === "" ? "~" : `~/${below}`;
}

type Badge = NonNullable<PickerRow["badge"]>;

/** The rows of a file: one for each tab it shows in, so that only the All
 * Projects row carries the badge of the project owning the file. */
function rowsOf(uri: string, roots: readonly string[], labelled: boolean, badge: Badge | null): PickerRow[] {
  const root = rootOf(roots, uri);
  const name = uris.name(uri);
  const badged = (row: PickerRow, tabs: string[]): PickerRow => ({ ...row, tabs, ...(badge === null ? {} : { badge }) });
  if (root !== undefined) {
    const path = uris.relative(root, uri)!;
    const row = rowFor({ uri, directory: root, path, name, ranges: [] }, labelled ? uris.name(root) : null);
    return [{ ...row, tabs: [PROJECT_TAB.id] }, badged(row, [ALL_TAB.id])];
  }
  const directory = readable(uris.parent(uri) ?? uri);
  const path = `${directory}/${name}`;
  return [badged(rowFor({ uri, directory, path, name, ranges: [] }, null), [ALL_TAB.id])];
}

/** Whether `error` says no package serves `@knot/projects`: it is not installed, or has no provider. */
function isAbsent(error: unknown): boolean {
  const code = errorCode(error);
  return code === "ContractNotFound" || code === "PackageNotInstalled";
}

/** The badge of the project owning each file, or none without `@knot/projects`. */
async function badgesOf(recent: readonly string[]): Promise<(Badge | null)[]> {
  try {
    const { projects } = await import("@knot/projects");
    return (await (await projects.client()).owners([...recent])).map((owner) => owner?.badge ?? null);
  } catch (error) {
    if (isAbsent(error)) return recent.map(() => null);
    throw error;
  }
}

/** The rows of the recent files that still exist, forgetting the others. */
export async function recentRows(roots: readonly string[]): Promise<PickerRow[]> {
  const recorded = await history.recent(HISTORY);
  const present = await existing(recorded, roots);
  await Promise.all(recorded.filter((uri) => !present.has(uri)).map((uri) => history.forget(HISTORY, uri)));
  const shown = recorded.filter((uri) => present.has(uri));
  const badges = await badgesOf(shown);
  return shown.flatMap((uri, index) => rowsOf(uri, roots, roots.length > 1, badges[index] ?? null));
}

/** Empties the list of recent files. */
export async function clearRecent() {
  await history.forget(HISTORY);
}
