import { hostError } from "./errors.js";
import { withFrame } from "./frames.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request } from "./requests.js";
import { arrayItems, expectFunction, type Fn, type Opts, record, string } from "./values.js";
import { workspaceDestination } from "./windows.js";

const watchListeners = new Map<number, Fn>();

export function folderConfigRoot() {
  return request("folderConfigRoot");
}
export function isFolderTrusted(uri: unknown) {
  return request("isFolderTrusted", string(uri, "resource URI must be text"));
}
export function requestFolderTrust(uri: unknown, options?: Opts) {
  return request("requestFolderTrust", string(uri, "resource URI must be text"), workspaceDestination(options));
}
export function readFileText(uri: unknown) {
  return request("readFileText", string(uri, "resource URI must be text"));
}
export async function listFiles(uri: unknown) {
  const entries = await request("listFiles", string(uri, "resource URI must be text"));
  return Object.freeze(entries.map((entry: Native) => Object.freeze({ uri: entry.uri, name: entry.name, kind: entry.kind, ignored: entry.ignored })));
}
export async function searchFiles(uri: unknown, query: unknown, options?: Opts) {
  const limit = options == null ? null : record(options, "search options must be an object").limit ?? null;
  if (limit !== null && (typeof limit !== "number" || !Number.isInteger(limit) || limit < 1)) throw new TypeError("search limit must be a positive integer");
  const directories = typeof uri === "string" ? [uri] : arrayItems(uri, (item: unknown) => string(item, "resource URI must be text"));
  const found = await request("searchFiles", directories, string(query, "search query must be text"), limit);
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
export function searchText(uri: unknown, query: unknown, options?: Opts) {
  const settings = options == null ? {} : record(options, "search options must be an object");
  const limit = settings.limit ?? null;
  if (limit !== null && (typeof limit !== "number" || !Number.isInteger(limit) || limit < 1)) throw new TypeError("search limit must be a positive integer");
  const flag = (value: unknown, message: string) => {
    if (value != null && typeof value !== "boolean") throw new TypeError(message);
    return value === true;
  };
  const globs = (value: unknown) => value == null ? [] : arrayItems(value, (glob: unknown) => string(glob, "search globs must be text"));
  const directories = typeof uri === "string" ? [uri] : arrayItems(uri, (item: unknown) => string(item, "resource URI must be text"));
  const arguments_ = [
    directories,
    string(query, "search query must be text"),
    flag(settings.caseSensitive, "caseSensitive must be a boolean"),
    flag(settings.wholeWord, "wholeWord must be a boolean"),
    flag(settings.regex, "regex must be a boolean"),
    globs(settings.include),
    globs(settings.exclude),
    limit,
    settings.group == null ? null : string(settings.group, "search group must be text"),
  ];
  return readItems(
    () => request("startTextSearch", ...arguments_),
    async (id) => {
      const read = await request("nextTextSearch", id);
      if (read.kind === "stopped") hostError("Cancelled");
      return read.kind === "ended" ? null : textSearchBatch(read);
    },
    (id) => request("closeTextSearch", id),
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
export function isFileIgnored(uri: unknown) {
  return request("isFileIgnored", string(uri, "resource URI must be text"));
}
export async function watchFiles(uri: unknown, listener: unknown, options?: Opts) {
  string(uri, "resource URI must be text");
  expectFunction(listener, "files.watch requires a listener");
  const settings = options === undefined ? {} : record(options, "watch options must be an object");
  const recursive = settings.recursive ?? false;
  if (typeof recursive !== "boolean") throw new TypeError("watch recursive must be a boolean");
  const includeHidden = settings.includeHidden ?? false;
  if (typeof includeHidden !== "boolean") throw new TypeError("watch includeHidden must be a boolean");
  const subscription = await registerCallable(
    (subscription: number) => watchListeners.set(subscription, listener),
    () => request("watchFiles", uri, recursive, includeHidden));
  const owned = ownership(() => watchListeners.delete(subscription),
    () => request("unwatchFiles", subscription));
  return disposableHandle(owned);
}
export async function onFileIndexChanged(root: unknown, listener: unknown) {
  string(root, "resource URI must be text");
  expectFunction(listener, "files.onIndexChanged requires a listener");
  const subscription = await registerCallable(
    (subscription: number) => watchListeners.set(subscription, listener),
    () => request("watchFileIndex", root));
  const owned = ownership(() => watchListeners.delete(subscription),
    () => request("unwatchFiles", subscription));
  return disposableHandle(owned);
}
globalThis.__knotDispatchWatchChange = async (subscription, uris) => {
  const listener = await callable(watchListeners, subscription);
  if (listener) await listener(Object.freeze([...uris]));
};

export async function statFile(uri: unknown) {
  const stat = await request("statFile", string(uri, "resource URI must be text"));
  return stat === null ? null : Object.freeze({ kind: stat.kind, version: stat.version });
}
export function createFile(uri: unknown) {
  return request("createFile", string(uri, "resource URI must be text"));
}
export function writeFileText(uri: unknown, text: unknown) {
  return request("writeFileText", string(uri, "resource URI must be text"),
    string(text, "file text must be text"));
}
export function createDirectory(uri: unknown) {
  return request("createDirectory", string(uri, "resource URI must be text"));
}
export function renameFile(from: unknown, to: unknown) {
  return request("renameFile",
    string(from, "resource URI must be text"), string(to, "resource URI must be text"));
}
export function copyFile(from: unknown, to: unknown) {
  return request("copyFile",
    string(from, "resource URI must be text"), string(to, "resource URI must be text"));
}
export async function revealFile(uri: unknown) {
  await request("revealFile", string(uri, "resource URI must be text"));
}
export async function deleteFile(uri: unknown, options?: Opts) {
  const permanent = options === undefined
    ? false
    : record(options, "delete options must be an object").permanent ?? false;
  if (typeof permanent !== "boolean") throw new TypeError("delete permanent must be a boolean");
  await request("deleteFile", string(uri, "resource URI must be text"), permanent);
}
