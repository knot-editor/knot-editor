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

type Badge = NonNullable<PickerRow["badge"]>;

/** The rows of a file: one for each tab it shows in, so that only the All
 * Projects row carries the badge of the project owning the file. */
function rowsOf(uri: string, roots: readonly string[], labelled: boolean, badge: Badge | null): PickerRow[] {
  const root = rootOf(roots, uri);
  const name = decoded(uri.slice(uri.lastIndexOf("/") + 1));
  const badged = (row: PickerRow, tabs: string[]): PickerRow => ({ ...row, tabs, ...(badge === null ? {} : { badge }) });
  if (root !== undefined) {
    const path = decoded(uri.slice(root.replace(/\/+$/, "").length + 1));
    const row = rowFor({ uri, directory: root, path, name, ranges: [] }, labelled ? rootName(root) : null);
    return [{ ...row, tabs: [PROJECT_TAB.id] }, badged(row, [ALL_TAB.id])];
  }
  const directory = tilde(decoded(parentOf(uri).replace(SCHEME, "")));
  const path = directory === "" ? name : `${directory}/${name}`;
  return [badged(rowFor({ uri, directory, path, name, ranges: [] }, null), [ALL_TAB.id])];
}

/** Whether `error` says no package serves `@knot/projects`: it is not installed, or has no provider. */
function isAbsent(error: unknown): boolean {
  return (error as { code?: string }).code === "ContractNotFound" || (error as Error).message.includes("is not installed");
}

/** The badge of the project owning each file, or none without `@knot/projects`. */
async function badgesOf(uris: readonly string[]): Promise<(Badge | null)[]> {
  try {
    const { projects } = await import("@knot/projects");
    return (await (await projects.client()).owners([...uris])).map((owner) => owner?.badge ?? null);
  } catch (error) {
    if (isAbsent(error)) return uris.map(() => null);
    throw error;
  }
}

/** The rows of the recent files that still exist, forgetting the others. */
export async function recentRows(roots: readonly string[]): Promise<PickerRow[]> {
  const recorded = await history.recent(HISTORY);
  const present = await existing(recorded, roots);
  await Promise.all(recorded.filter((uri) => !present.has(uri)).map((uri) => history.forget(HISTORY, uri)));
  const uris = recorded.filter((uri) => present.has(uri));
  const badges = await badgesOf(uris);
  return uris.flatMap((uri, index) => rowsOf(uri, roots, roots.length > 1, badges[index] ?? null));
}

/** Empties the list of recent files. */
export async function clearRecent() {
  await history.forget(HISTORY);
}
