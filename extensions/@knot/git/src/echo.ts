// Telling the watcher's report of an index this package wrote from one that
// something else did. An operation notes the index's version after `git` exits
// and before it reports the change, so whatever wrote the index up to then is
// covered by the refresh that follows; a report of the index is an echo while
// it still has that version. The watcher may see the write before the operation
// notes it, so a report of the index waits for a write in progress.
import { files } from "knot";
import { trimmed } from "./uri.js";

type Index = {
  readonly uri: string;
  /** The version after the last operation. */
  version: string | null;
  /** Settles once the last operation that wrote the index has noted its version. */
  writing: Promise<unknown>;
};

/** The index of each watched repository. */
const indexes = new Map<string, Index>();

/** Starts noting the versions of `index`, the URI of the repository's index, for `noteIndex` and `isEcho`. */
export function followIndex(repository: string, index: string) {
  indexes.set(trimmed(repository), { uri: index, version: null, writing: Promise.resolve() });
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

/**
 * Runs `write`, an operation that writes the index, and notes the version it
 * leaves; `isEcho` waits for both. The caller reports the repository as
 * changed afterwards. Operations are exclusive, so at most one runs.
 */
export async function writingIndex<T>(repository: string, write: () => Promise<T>): Promise<T> {
  const index = indexes.get(trimmed(repository));
  const written = write().then(async (result) => {
    await noteIndex(repository);
    return result;
  });
  if (index !== undefined) index.writing = written.catch(() => {});
  return await written;
}

/** Whether the changed URIs name only the repository's index, as the last operation left it. */
export async function isEcho(repository: string, uris: readonly string[]): Promise<boolean> {
  const index = indexes.get(trimmed(repository));
  if (index === undefined) return false;
  // The watcher may escape the same path differently.
  const path = decodeURIComponent(index.uri);
  if (!uris.every((uri) => decodeURIComponent(uri) === path)) return false;
  await index.writing;
  return index.version !== null && (await versionOf(index.uri)) === index.version;
}
