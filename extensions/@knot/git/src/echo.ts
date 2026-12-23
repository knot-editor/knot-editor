// Telling the watcher's report of an index this package wrote from one that
// something else did. An operation notes the index's version after `git` exits
// and before it reports the change, so whatever wrote the index up to then is
// covered by the refresh that follows; a report of the index is an echo while
// it still has that version.
import { files } from "knot";
import { trimmed } from "./uri.js";

/** The index of each watched repository, and its version after the last operation. */
const indexes = new Map<string, { readonly uri: string; version: string | null }>();

/** Starts noting the versions of `index`, the URI of the repository's index, for `noteIndex` and `isEcho`. */
export function followIndex(repository: string, index: string) {
  indexes.set(trimmed(repository), { uri: index, version: null });
}

export function unfollowIndex(repository: string) {
  indexes.delete(trimmed(repository));
}

const versionOf = async (uri: string) => (await files.stat(uri).catch(() => null))?.version ?? null;

/** Notes the index's version. Whoever calls it reports the repository as changed afterwards. */
export async function noteIndex(repository: string) {
  const index = indexes.get(trimmed(repository));
  if (index !== undefined) index.version = await versionOf(index.uri);
}

/** Whether the changed URIs name only the repository's index, as the last operation left it. */
export async function isEcho(repository: string, uris: readonly string[]): Promise<boolean> {
  const index = indexes.get(trimmed(repository));
  if (index === undefined || index.version === null) return false;
  // The watcher may escape the same path differently.
  const path = decodeURIComponent(index.uri);
  if (!uris.every((uri) => decodeURIComponent(uri) === path)) return false;
  return (await versionOf(index.uri)) === index.version;
}
