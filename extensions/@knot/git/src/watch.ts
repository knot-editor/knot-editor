// Watching repository metadata. A commit, checkout, reset, or `git add` made
// outside Knot changes HEAD, a ref, `packed-refs`, or the index, so those are
// watched for each repository the backend has served and `vcs` is told when
// one moves, unless it is the index as this package's own operation left it,
// which the operation has reported. The directories are watched with
// `includeHidden`, since `.git` is hidden, and the object store is left alone:
// it is large and busy, and nothing the baselines depend on is found there. The
// working tree is watched too, since an edit on disk changes the status; a
// batch of only ignored files, such as a build's output, is skipped. Finding
// repositories is slow in a large one, so it is asked for again only when one
// appears or goes: when `.gitmodules` or a submodule's checkout changes, when a
// git directory is gone, and when one appears below a root that was searched
// for them.
import { files } from "knot";
import type { Disposable } from "knot";
import { vcs } from "@knot/vcs";
import { followIndex, isEcho, unfollowIndex } from "./echo.js";
import { git } from "./git.js";
import { repositoriesChanged } from "./operation.js";
import { DEPTH, isRepository, submodulesMoved } from "./repositories.js";
import { ancestor, below, contains, relative, trimmed } from "./uri.js";

/** What a repository's watches hold. */
type Watched = { readonly disposables: Disposable[] };

const watched = new Map<string, Promise<Watched | null>>();

/** The URI of an absolute path as Git prints it: `/a/b`, or `C:/a/b` on Windows. */
function toUri(path: string): string {
  const encoded = path
    .split("/")
    .map((segment, index) => (index === 0 && /^[A-Za-z]:$/.test(segment) ? segment : encodeURIComponent(segment)))
    .join("/");
  return encoded.startsWith("/") ? `file://${encoded}` : `file:///${encoded}`;
}

/** Whether Git printed an absolute path. */
function isAbsolute(path: string | undefined): path is string {
  return path !== undefined && (path.startsWith("/") || /^[A-Za-z]:\//.test(path));
}

/** Whether a changed URI is one a baseline depends on: HEAD, the index, packed refs, or a ref. */
function matters(uri: string, directories: readonly string[]): boolean {
  if (directories.includes(trimmed(uri))) return true;
  return /\/(HEAD|index|packed-refs)$/.test(uri) || uri.includes("/refs/");
}

/** Whether any of the changed URIs is one the ignore policy keeps. */
async function anyTracked(uris: readonly string[]): Promise<boolean> {
  for (const uri of uris) {
    if (!(await files.isIgnored(uri).catch(() => false))) return true;
  }
  return false;
}

async function start(repository: string): Promise<Watched | null> {
  const result = await git(repository, [
    "rev-parse", "--absolute-git-dir", "--path-format=absolute", "--git-common-dir",
  ]);
  if (result === null || result.exitCode !== 0) return null;
  const [gitDir, commonDir] = result.stdout.split("\n");
  if (!isAbsolute(gitDir) || !isAbsolute(commonDir)) return null;
  const own = toUri(gitDir);
  const common = toUri(commonDir);
  const directories = [...new Set([own, common])];
  const refs = below(common, "refs");
  const everything = [...directories, refs];
  const disposables: Disposable[] = [];
  const stop = async () => {
    for (const disposable of disposables.splice(0)) await disposable[Symbol.asyncDispose]().catch(() => {});
    watched.delete(repository);
    unfollowIndex(repository);
  };
  const trace = async (message: string) => {
    try {
      await (await vcs.client()).trace({ backend: "git", repository, message });
    } catch {
      // `@knot/vcs` stopped: nothing to trace to.
    }
  };
  const listener = async (uris: readonly string[]) => {
    const relevant = uris.filter((uri) => matters(uri, everything));
    void trace(`metadata batch of ${uris.length} (${relevant.length} relevant): ${uris.slice(0, 3).join(" ")}`);
    if (relevant.length === 0) return;
    if (await isEcho(repository, relevant)) {
      void trace("index as our own operation left it");
      return;
    }
    // A deleted repository ends its watches, and the files in it have no baseline.
    const gone = (await files.stat(own).catch(() => null)) === null;
    if (gone) {
      await stop();
      await repositoriesChanged();
      return;
    }
    try {
      void trace("calling changed");
      await (await vcs.client()).changed({ backend: "git", repository });
    } catch {
      // `@knot/vcs` stopped: the next lookup watches again.
    }
  };
  const tree = async (uris: readonly string[]) => {
    void trace(`working tree batch of ${uris.length}`);
    if (uris.includes(below(repository, ".gitmodules")) || (await submodulesMoved(repository, uris))) await repositoriesChanged();
    if (!(await anyTracked(uris))) return;
    try {
      await (await vcs.client()).statusChanged({ backend: "git", repository });
    } catch {
      // `@knot/vcs` stopped: the next lookup watches again.
    }
  };
  followIndex(repository, below(own, "index"));
  try {
    for (const directory of directories) {
      disposables.push(await files.watch(directory, listener, { includeHidden: true }));
    }
    disposables.push(await files.watch(refs, listener, { recursive: true, includeHidden: true }));
    disposables.push(await files.watch(repository, tree, { recursive: true }));
  } catch {
    await stop();
    return null;
  }
  return { disposables };
}

/** Starts watching the repository's metadata unless it already is. Resolves once the watches run. */
export async function watch(repository: string): Promise<void> {
  const key = trimmed(repository);
  if (!watched.has(key)) watched.set(key, start(key).catch(() => null));
  await watched.get(key);
}

/** A root that is in no repository, watched for ones appearing below it. */
type Searched = {
  /** The repositories the last search found. */
  found: readonly string[];
  /** Those reported since, which a search may leave out, such as one in an ignored folder. */
  readonly reported: Set<string>;
  watch: Disposable | null;
};

const searched = new Map<string, Searched>();

/** Whether a changed URI lies where the search looks, in a repository that has not been reported. */
async function anyNew(root: string, entry: Searched, uris: readonly string[]): Promise<boolean> {
  const candidates = new Set([root]);
  for (const uri of uris) {
    if (entry.found.some((repository) => contains(repository, uri))) continue;
    const levels = relative(root, uri)?.split("/").length ?? 0;
    for (let depth = 1; depth <= Math.min(levels, DEPTH); depth += 1) candidates.add(ancestor(uri, levels - depth));
  }
  let found = false;
  for (const candidate of candidates) {
    if (!(await isRepository(candidate))) entry.reported.delete(candidate);
    else if (!entry.reported.has(candidate)) {
      entry.reported.add(candidate);
      found = true;
    }
  }
  return found;
}

/** Watches `root` for new repositories when it is in none, given the ones `found` for it. */
export async function watchRoot(root: string, found: readonly string[]): Promise<void> {
  const key = trimmed(root);
  const known = searched.get(key);
  if (found.some((repository) => contains(repository, key))) {
    searched.delete(key);
    await known?.watch?.[Symbol.asyncDispose]().catch(() => {});
    return;
  }
  if (known !== undefined) {
    known.found = found;
    return;
  }
  const entry: Searched = { found, reported: new Set(), watch: null };
  searched.set(key, entry);
  const listener = async (uris: readonly string[]) => {
    if (await anyNew(key, entry, uris)) await repositoriesChanged();
  };
  try {
    entry.watch = await files.watch(key, listener, { recursive: true, includeHidden: true });
  } catch {
    searched.delete(key);
  }
}
