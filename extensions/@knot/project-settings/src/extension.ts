// Project settings: a `.editorconfig` or `.knot/settings.json` in a folder
// applies its values to every document under that folder; within a folder the
// `.editorconfig` is written first, so Knot's own file wins. For each opened document the package reads
// the files on the way from the document's folder up to the filesystem root
// and writes each one scoped by the folder's path, from the root down, so the
// nearest file wins. It watches every folder it scanned and its `.knot`
// folder; when a file changes, appears, or goes away, it takes back what the
// file wrote, reads it again, and rewrites the files below it so they still
// come later and keep winning.
import { documents, files, settings, workbench } from "knot";
import { parseEditorConfig } from "./editorconfig.js";
import { escapeGlob } from "./glob.js";
import type { Disposable, DocumentInfo, JsonValue } from "knot";

const FILE = ".knot/settings.json";
const EDITORCONFIG = ".editorconfig";

type Scope = { path: string; language?: string };

/** What one file wrote, so it can be taken back or written again. */
type Written = { key: string; value: JsonValue; scope: Scope }[];

/** The watches of one scanned folder: the folder itself and its `.knot` folder when it exists. */
type Watches = { folder: Disposable | null; knot: Disposable | null };

const isObject = (value: unknown): value is Record<string, JsonValue> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const isDrive = (segment: string) => /^[A-Za-z]:$/.test(segment);

/** The folder URIs from the root down to the document's folder, without trailing slashes; a Windows drive is its own root, otherwise the root is the bare scheme and authority. */
function folders(resource: string): string[] {
  const match = /^([^:/]+:\/\/[^/]*)(\/.*)$/.exec(resource);
  if (match === null) return [];
  const path = match[2]!.split("/").slice(1, -1);
  const windowsDrive = match[1] === "file://" && path.length > 0 && isDrive(path[0]!);
  const result = windowsDrive ? [] : [match[1]!];
  for (let depth = 1; depth <= path.length; depth += 1) result.push(`${match[1]}/${path.slice(0, depth).join("/")}`);
  return result;
}

/** The folder's path as documents read it. */
const pathOf = (folder: string) => decodeURIComponent(/^[^:/]+:\/\/[^/]*(.*)$/.exec(folder)![1]!);

/** The folder's own URI, which for a root keeps its slash. */
const uriOf = (folder: string) =>
  /^[^:/]+:\/\/[^/]*$/.test(folder) || /^file:\/\/\/[A-Za-z]:$/.test(folder) ? `${folder}/` : folder;

/** The glob matching every path below a folder, its own characters escaped. */
const below = (folder: string) => `${escapeGlob(pathOf(folder))}/**`;

const failure = (error: unknown) => (error instanceof Error ? error.message : String(error));

const dispose = async (watch: Disposable | null) => {
  if (watch !== null) await watch[Symbol.asyncDispose]();
};

/** Watches `uri`, or returns null when it is missing or cannot be watched. */
async function watch(uri: string, listener: (uris: readonly string[]) => void): Promise<Disposable | null> {
  try {
    return await files.watch(uri, listener, { includeHidden: true });
  } catch {
    return null;
  }
}

export async function start() {
  const watched = new Map<string, Watches>();
  const loaded = new Map<string, Written>();

  // Opens and watch batches run one at a time, so writes keep their root-down order.
  let queue = Promise.resolve();
  const enqueue = (task: () => Promise<void>) => {
    queue = queue.then(task).catch(() => {});
  };

  /** Writes one value, recording it in `written`, or records why it could not be applied. */
  async function apply(written: Written, problems: string[], key: string, value: JsonValue, scope: Scope) {
    try {
      await settings.set({ [key]: value } as never, scope);
      written.push({ key, value, scope });
    } catch (error) {
      problems.push(`${key}: ${failure(error)}`);
    }
  }

  /** The text of a file, or null when it is missing or unreadable (reported). */
  async function read(uri: string): Promise<string | null> {
    try {
      return await files.readText(uri);
    } catch (error) {
      if ((error as { code?: string }).code !== "ResourceNotFound") await notice(uri, [failure(error)]);
      return null;
    }
  }

  /** Writes the folder's `.editorconfig`, reporting what it cannot apply. */
  async function loadEditorConfig(folder: string, written: Written) {
    const uri = `${folder}/${EDITORCONFIG}`;
    const text = await read(uri);
    if (text === null) return;
    const parsed = parseEditorConfig(pathOf(folder), text);
    const problems = [...parsed.problems];
    for (const { key, value, scope } of parsed.writes) await apply(written, problems, key, value, scope);
    if (problems.length > 0) await notice(uri, problems);
  }

  /** Writes the folder's `.knot/settings.json`, reporting what it cannot apply. */
  async function loadKnotSettings(folder: string, written: Written) {
    const uri = `${folder}/${FILE}`;
    const text = await read(uri);
    if (text === null) return;
    const problems: string[] = [];
    let data: unknown;
    try {
      data = JSON.parse(text);
    } catch (error) {
      await notice(uri, [`invalid JSON: ${failure(error)}`]);
      return;
    }
    if (!isObject(data)) {
      await notice(uri, ["the top level must be an object"]);
      return;
    }
    const path = below(folder);
    const write = async (values: Record<string, JsonValue>, scope: Scope) => {
      for (const [key, value] of Object.entries(values)) await apply(written, problems, key, value, scope);
    };
    const { languages, ...own } = data;
    await write(own, { path });
    if (languages !== undefined) {
      if (!isObject(languages)) problems.push("languages: must be an object");
      else {
        for (const [language, values] of Object.entries(languages)) {
          if (isObject(values)) await write(values, { path, language });
          else problems.push(`languages.${language}: must be an object`);
        }
      }
    }
    if (problems.length > 0) await notice(uri, problems);
  }

  /** Writes the folder's `.editorconfig`, then its `.knot/settings.json`, so Knot's own file wins. */
  async function load(folder: string) {
    const written: Written = [];
    loaded.set(folder, written);
    await loadEditorConfig(folder, written);
    await loadKnotSettings(folder, written);
  }

  /** Takes back what the folder's file wrote, reads it again, and rewrites the files below it after it. */
  async function reload(folder: string) {
    for (const { key, scope } of loaded.get(folder) ?? []) await settings.reset(key as never, scope);
    loaded.delete(folder);
    await load(folder);
    const nested = [...loaded.keys()]
      .filter((other) => other.startsWith(`${folder}/`))
      .sort((a, b) => a.length - b.length);
    for (const other of nested) {
      for (const { key, value, scope } of loaded.get(other)!) await settings.set({ [key]: value } as never, scope);
    }
  }

  /** Watches the folder's `.knot` folder again, as it may have been created or replaced. */
  async function watchKnot(folder: string) {
    const watches = watched.get(folder)!;
    await dispose(watches.knot);
    const knot = `${folder}/.knot`;
    watches.knot = await watch(knot, (uris) => {
      if (uris.includes(`${folder}/${FILE}`) || uris.includes(knot)) enqueue(() => reload(folder));
    });
  }

  /** Starts watching a newly scanned folder and loads its file. */
  async function scan(folder: string) {
    const knot = `${folder}/.knot`;
    const watches: Watches = { folder: null, knot: null };
    watched.set(folder, watches);
    watches.folder = await watch(uriOf(folder), (uris) => {
      const own = [knot, uriOf(folder), `${folder}/${EDITORCONFIG}`];
      if (!uris.some((uri) => own.includes(uri))) return;
      enqueue(async () => {
        await watchKnot(folder);
        await reload(folder);
      });
    });
    await watchKnot(folder);
    await load(folder);
  }

  async function notice(uri: string, problems: string[]) {
    await workbench.showNotice({
      title: "Project settings",
      message: `${pathOf(uri)}: ${problems.join("; ")}`,
      severity: "warning",
    });
  }

  await documents.track((info: DocumentInfo) => {
    const resource = info.resourceUri;
    if (resource === null) return;
    enqueue(async () => {
      for (const folder of folders(resource)) if (!watched.has(folder)) await scan(folder);
    });
  });
}
