// Stored files, and watches that hear what a test reports.
import type * as Knot from "knot";
import { disposers, hostError, maybeFail, nextId, notFaked, state, type KnotApi } from "./state.js";

/** Only a blank query, which matches every candidate, in order: ranking is native. */
function matchCandidates(query: string, candidates: readonly string[]): Knot.CompletionMatch[] {
  if (query.trim() !== "") return notFaked("matching a query")();
  return candidates.map((_, index) => ({ index, ranges: [] }));
}

/** Seeds a stored file for `files`; its parent directories exist implicitly.
 * No watcher hears of it: a test reports changes with `notifyWatchers`. */
export function seedFile(uri: string, text: string) {
  state.files.set(uri, text);
  state.fileVersions.set(uri, nextId("version"));
}

/** The URIs with a live `files.watch`. */
export function watchedUris(): string[] {
  return state.fileWatches.filter((watch) => !watch.index).map((watch) => watch.uri);
}

/** The roots with a live `files.onIndexChanged` feed. */
export function indexFeedRoots(): string[] {
  return state.fileWatches.filter((watch) => watch.index).map((watch) => watch.uri);
}

/** Delivers a batch of changed URIs to the watches and index feeds of
 * `watched`, as when the platform drops events and names the watched URI
 * itself. */
export function notifyWatchers(watched: string, uris: readonly string[]) {
  for (const watch of [...state.fileWatches]) {
    if (watch.uri === watched) void watch.listener([...uris]);
  }
}

/** Removes a stored file. */
export function removeFile(uri: string) {
  state.files.delete(uri);
  state.fileVersions.delete(uri);
}

function fileKind(uri: string): Knot.FileKind | null {
  if (state.files.has(uri)) return "file";
  if (state.directories.has(uri)) return "directory";
  const directory = uri.endsWith("/") ? uri : `${uri}/`;
  for (const file of state.files.keys()) if (file.startsWith(directory)) return "directory";
  return null;
}

/** The stored files and directories at or under `uri`, which may itself be a file. */
function storedUnder(uri: string): string[] {
  const within = (stored: string) => stored === uri || stored.startsWith(`${uri}/`);
  return [...state.files.keys(), ...state.directories].filter(within);
}

/** Creates the missing directories above `uri`, or throws when a file is in the way. */
function makeParents(uri: string) {
  const root = /^[a-z][a-z0-9+.-]*:\/\/[^/]*/i.exec(uri)![0];
  const missing: string[] = [];
  for (let parent = uri.slice(0, uri.lastIndexOf("/")); parent.length > root.length; parent = parent.slice(0, parent.lastIndexOf("/"))) {
    const kind = fileKind(parent);
    if (kind === "file") throw hostError("ResourceWrongKind");
    if (kind === null) missing.push(parent);
  }
  for (const directory of missing) state.directories.add(directory);
}

export function checkedFileUri(uri: string): string {
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(uri)) throw hostError("InvalidUri");
  return uri.length > 1 && uri.endsWith("/") ? uri.slice(0, -1) : uri;
}

/** The URIs `files.reveal` showed in the file manager, oldest first. */
export function revealed(): readonly string[] {
  return state.revealed;
}

export const completionApi: KnotApi["completion"] = {
  match: async (query, candidates) => matchCandidates(query, candidates),
};

export const filesApi: KnotApi["files"] = {
  readText: async (uri) => {
    maybeFail("files.readText");
    const checked = checkedFileUri(uri);
    const kind = fileKind(checked);
    if (kind === null) throw hostError("ResourceNotFound");
    if (kind === "directory") throw hostError("ResourceWrongKind");
    return state.files.get(checked)!.replace(/^\uFEFF/, "");
  },
  list: async (uri) => {
    maybeFail("files.list");
    const checked = checkedFileUri(uri);
    const kind = fileKind(checked);
    if (kind === null) throw hostError("ResourceNotFound");
    if (kind === "file") throw hostError("ResourceWrongKind");
    const entries = new Map<string, Knot.FileEntry>();
    for (const file of state.files.keys()) {
      if (!file.startsWith(`${checked}/`)) continue;
      const name = file.slice(checked.length + 1).split("/")[0]!;
      const child = `${checked}/${name}`;
      entries.set(name, { uri: child, name, kind: fileKind(child)!, ignored: false });
    }
    return [...entries.values()];
  },
  search: async (uri, query, options) => {
    maybeFail("files.search");
    const paths: { uri: string; directory: string; path: string }[] = [];
    for (const searched of typeof uri === "string" ? [uri] : uri) {
      const checked = checkedFileUri(searched);
      const kind = fileKind(checked);
      if (kind === null) throw hostError("ResourceNotFound");
      if (kind === "file") throw hostError("ResourceWrongKind");
      paths.push(
        ...[...state.files.keys()]
          .filter((file) => file.startsWith(`${checked}/`))
          .map((file) => ({ uri: file, directory: checked, path: file.slice(checked.length + 1) }))
          .sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0)),
      );
    }
    const limit = options?.limit ?? 100;
    const matched = matchCandidates(query, paths.map((file) => file.path));
    return {
      results: matched.slice(0, limit).map(({ index, ranges }) => {
        const file = paths[index]!;
        return { ...file, name: file.path.slice(file.path.lastIndexOf("/") + 1), ranges };
      }),
      more: matched.length > limit,
    };
  },
  searchText: notFaked("files.searchText"),
  isIgnored: notFaked("files.isIgnored"),
  watch: async (uri, listener) => {
    maybeFail("files.watch");
    const checked = checkedFileUri(uri);
    if (fileKind(checked) === null) throw hostError("ResourceNotFound");
    const entry = { uri: checked, index: false, listener };
    state.fileWatches.push(entry);
    return {
      ...disposers(async () => {
        state.fileWatches = state.fileWatches.filter((candidate) => candidate !== entry);
      }),
    };
  },
  onIndexChanged: async (root, listener) => {
    maybeFail("files.onIndexChanged");
    const checked = checkedFileUri(root);
    if (fileKind(checked) !== "directory") throw hostError("ProviderFailure");
    const entry = { uri: checked, index: true, listener };
    state.fileWatches.push(entry);
    return {
      ...disposers(async () => {
        state.fileWatches = state.fileWatches.filter((candidate) => candidate !== entry);
      }),
    };
  },
  stat: async (uri) => {
    maybeFail("files.stat");
    const checked = checkedFileUri(uri);
    const kind = fileKind(checked);
    return kind === null ? null : { kind, version: state.fileVersions.get(checked) ?? null };
  },
  writeText: async (uri, text) => {
    maybeFail("files.writeText");
    const checked = checkedFileUri(uri);
    if (fileKind(checked) === "directory") throw hostError("ResourceWrongKind");
    makeParents(checked);
    seedFile(checked, text);
    return checked;
  },
  createFile: async (uri) => {
    maybeFail("files.createFile");
    const checked = checkedFileUri(uri);
    if (fileKind(checked) !== null) throw hostError("ResourceAlreadyExists");
    makeParents(checked);
    seedFile(checked, "");
    return checked;
  },
  createDirectory: async (uri) => {
    maybeFail("files.createDirectory");
    const checked = checkedFileUri(uri);
    if (fileKind(checked) !== null) throw hostError("ResourceAlreadyExists");
    makeParents(checked);
    state.directories.add(checked);
    return checked;
  },
  rename: async (from, to) => {
    maybeFail("files.rename");
    const source = checkedFileUri(from);
    const target = checkedFileUri(to);
    if (fileKind(source) === null) throw hostError("ResourceNotFound");
    if (fileKind(target) !== null) throw hostError("ResourceAlreadyExists");
    makeParents(target);
    for (const stored of storedUnder(source)) {
      const moved = target + stored.slice(source.length);
      if (state.files.has(stored)) {
        state.files.set(moved, state.files.get(stored)!);
        state.fileVersions.set(moved, state.fileVersions.get(stored)!);
        state.files.delete(stored);
        state.fileVersions.delete(stored);
      } else {
        state.directories.delete(stored);
        state.directories.add(moved);
      }
    }
    return target;
  },
  copy: async (from, to) => {
    maybeFail("files.copy");
    const source = checkedFileUri(from);
    const target = checkedFileUri(to);
    if (fileKind(source) === null) throw hostError("ResourceNotFound");
    if (fileKind(target) !== null) throw hostError("ResourceAlreadyExists");
    makeParents(target);
    for (const stored of storedUnder(source)) {
      const copied = target + stored.slice(source.length);
      if (state.files.has(stored)) seedFile(copied, state.files.get(stored)!);
      else state.directories.add(copied);
    }
    return target;
  },
  reveal: async (uri) => {
    maybeFail("files.reveal");
    state.revealed.push(checkedFileUri(uri));
  },
  delete: async (uri) => {
    maybeFail("files.delete");
    const checked = checkedFileUri(uri);
    if (fileKind(checked) === null) throw hostError("ResourceNotFound");
    for (const stored of storedUnder(checked)) {
      state.files.delete(stored);
      state.fileVersions.delete(stored);
      state.directories.delete(stored);
    }
  },
};
