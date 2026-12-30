import { hostError } from "./errors.js";
import { withFrame } from "./frames.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request } from "./requests.js";
import { expectFunction, type Fn, type Opts, record } from "./values.js";
import { workspaceDestination } from "./windows.js";

const watchListeners = new Map<number, Fn>();

export function folderConfigRoot() {
  return request("folderConfigRoot");
}
export function isFolderTrusted(uri: Native) {
  return request("isFolderTrusted", { uri });
}
export async function requestFolderTrust(uri: Native, options?: Opts) {
  return request("requestFolderTrust", { uri, target: workspaceDestination(options) });
}
export function readFileText(uri: Native) {
  return request("readFileText", { uri });
}
export async function listFiles(uri: Native) {
  const entries = await request("listFiles", { uri });
  return Object.freeze(entries.map((entry: Native) => Object.freeze({ uri: entry.uri, name: entry.name, kind: entry.kind, ignored: entry.ignored })));
}
// A search reads one directory or several in order.
function searchDirectories(uri: Native) {
  return typeof uri === "string" ? [uri] : uri;
}
export async function searchFiles(uri: Native, query: Native, options?: Opts) {
  const { limit }: Opts = options == null ? {} : record(options, "search options must be an object");
  const found = await request("searchFiles", { directories: searchDirectories(uri), query, limit });
  return Object.freeze({
    results: Object.freeze(found.results.map((hit: Native) => Object.freeze({
      uri: hit.uri,
      directory: hit.directory,
      path: hit.path,
      name: hit.name,
      ranges: Object.freeze(hit.ranges.map((range: Native) => Object.freeze([range[0], range[1]]))),
    }))),
    more: found.more,
  });
}
// The items of a native operation that produces them over time, for one reader:
// it starts on the first read, and `next` resolves null after the last item.
// Leaving the loop closes it, outside the reader's command, since a cancelled
// command could no longer ask for that.
async function* readItems<T>(
  start: () => Promise<Native>,
  next: (id: Native) => Promise<T | null>,
  close: (id: Native) => Promise<unknown>,
): AsyncGenerator<T, void, void> {
  const id = await start();
  let ended = false;
  try {
    while (true) {
      const item = await next(id);
      if (item === null) {
        ended = true;
        return;
      }
      yield item;
    }
  } finally {
    if (!ended) await withFrame(null, () => close(id));
  }
}
export function searchText(uri: Native, query: Native, options?: Opts) {
  const { caseSensitive, wholeWord, regex, include, exclude, limit, group }: Opts =
    options == null ? {} : record(options, "search options must be an object");
  return readItems(
    () => request("startTextSearch", {
      directories: searchDirectories(uri), query, caseSensitive, wholeWord, regex, include, exclude, limit, group,
    }),
    async (search) => {
      const read = await request("nextTextSearch", { search });
      if (read.kind === "stopped") hostError("Cancelled");
      return read.kind === "ended" ? null : textSearchBatch(read);
    },
    (search) => request("closeTextSearch", { search }),
  );
}
function textSearchBatch(found: Native) {
  return Object.freeze({
    files: Object.freeze(found.files.map((file: Native) => Object.freeze({
      uri: file.uri,
      document: file.document,
      directory: file.directory,
      path: file.path,
      lines: Object.freeze(file.lines.map((line: Native) => Object.freeze({
        line: line.line,
        text: line.text,
        ranges: Object.freeze(line.ranges.map((range: Native) => Object.freeze([range[0], range[1]]))),
      }))),
    }))),
    more: found.more,
  });
}
export function isFileIgnored(uri: Native) {
  return request("isFileIgnored", { uri });
}
async function watching(listener: Fn, start: () => Promise<number>) {
  const subscription = await registerCallable(
    (subscription: number) => watchListeners.set(subscription, listener), start);
  return disposableHandle(ownership(() => watchListeners.delete(subscription),
    () => request("unwatchFiles", { subscription })));
}
export async function watchFiles(uri: Native, listener: unknown, options?: Opts) {
  expectFunction(listener, "files.watch requires a listener");
  const { recursive, includeHidden }: Opts =
    options === undefined ? {} : record(options, "watch options must be an object");
  return watching(listener, () => request("watchFiles", { uri, recursive, includeHidden }));
}
export async function onFileIndexChanged(root: Native, listener: unknown) {
  expectFunction(listener, "files.onIndexChanged requires a listener");
  return watching(listener, () => request("watchFileIndex", { uri: root }));
}
globalThis.__knotDispatchWatchChange = async (subscription, uris) => {
  const listener = await callable(watchListeners, subscription);
  if (listener) await listener(Object.freeze([...uris]));
};

export async function statFile(uri: Native) {
  const stat = await request("statFile", { uri });
  return stat === null ? null : Object.freeze({ kind: stat.kind, version: stat.version });
}
export function createFile(uri: Native) {
  return request("createFile", { uri });
}
export function writeFileText(uri: Native, text: Native) {
  return request("writeFileText", { uri, text });
}
export function createDirectory(uri: Native) {
  return request("createDirectory", { uri });
}
export function renameFile(from: Native, to: Native) {
  return request("renameFile", { from, to });
}
export function copyFile(from: Native, to: Native) {
  return request("copyFile", { from, to });
}
export async function revealFile(uri: Native) {
  await request("revealFile", { uri });
}
export async function deleteFile(uri: Native, options?: Opts) {
  const { permanent }: Opts = options === undefined ? {} : record(options, "delete options must be an object");
  await request("deleteFile", { uri, permanent });
}
