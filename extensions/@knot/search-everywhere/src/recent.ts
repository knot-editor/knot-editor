// Recently active files and documents: recorded when an editor tab becomes
// active, whatever opened it, and ordered for the picker.
import { completion, documents, files, history, windows } from "knot";
import type { ApplicationEvent, DocumentInfo, ViewNodeTarget, ViewTarget, WindowTarget } from "knot";

export const HISTORY = "recent-files";
export const BUFFER_HISTORY = "recent-buffers";
export const ACTION_HISTORY = "recent-actions";

/** The document a tab or an editor view presents, or null for anything else. */
export async function documentOf(target: ViewTarget | ViewNodeTarget): Promise<DocumentInfo | null> {
  const window = await windows.get(target.window);
  const document = window === null ? null : windows.findView(window, target)?.view.document;
  return document == null ? null : documents.get(document);
}

/** The URI of the file a tab or an editor view presents, or null for anything else. */
async function fileOf(target: ViewTarget | ViewNodeTarget): Promise<string | null> {
  return (await documentOf(target))?.resourceUri ?? null;
}

let recording: Promise<unknown> = Promise.resolve();

/**
 * Records the document and file of a newly active tab. Recordings run in
 * event order, so the newest tab ends up first.
 */
export function recordActive(event: ApplicationEvent): Promise<void> {
  if (event.type !== "activeTargetChanged" || event.activeTarget === null) return Promise.resolve();
  const target = event.activeTarget;
  const run = recording.then(async () => {
    const document = await documentOf(target);
    if (document === null) return;
    await history.record(BUFFER_HISTORY, document.id);
    if (document.resourceUri !== null) await history.record(HISTORY, document.resourceUri);
  });
  recording = run.catch(() => {});
  return run;
}

export const parentOf = (uri: string) => uri.slice(0, uri.lastIndexOf("/"));

/** The root containing `uri`, if any. */
export function rootOf(roots: readonly string[], uri: string): string | undefined {
  return roots.find((root) => uri.startsWith(`${root.replace(/\/+$/, "")}/`));
}

/** The URIs among `uris` that exist. A provider failure keeps the entry. */
export async function existing(uris: readonly string[], roots: readonly string[]): Promise<Set<string>> {
  // The workspace index answers listings but hides ignored entries, so a name
  // in a listing proves existence and its absence proves nothing.
  const confirmed = new Set<string>();
  const directories = new Set(uris.filter((uri) => rootOf(roots, uri) !== undefined).map(parentOf));
  await Promise.all(
    [...directories].map(async (directory) => {
      try {
        for (const entry of await files.list(directory)) confirmed.add(entry.uri);
      } catch {
        // Left to the stat below.
      }
    }),
  );
  const present = new Set(confirmed);
  await Promise.all(
    uris
      .filter((uri) => !confirmed.has(uri))
      .map(async (uri) => {
        try {
          if ((await files.stat(uri)) !== null) present.add(uri);
        } catch {
          present.add(uri);
        }
      }),
  );
  return present;
}

export function decoded(text: string): string {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
}

/** A recent file under one of the roots, with its path below that root. */
export interface RecentFile {
  readonly uri: string;
  readonly root: string;
  readonly path: string;
}

/** The recent files under `roots`, most recent first, without `current`. */
export async function recentIn(roots: readonly string[], current: string | null): Promise<RecentFile[]> {
  const inRoots = (await history.recent(HISTORY)).filter((uri) => uri !== current && rootOf(roots, uri) !== undefined);
  const present = await existing(inRoots, roots);
  await Promise.all(inRoots.filter((uri) => !present.has(uri)).map((uri) => history.forget(HISTORY, uri)));
  return inRoots
    .filter((uri) => present.has(uri))
    .map((uri) => {
      const root = rootOf(roots, uri)!;
      return { uri, root, path: decoded(uri.slice(root.replace(/\/+$/, "").length + 1)) };
    });
}

/**
 * The recent files under `roots`, most recent first, without the file the
 * window's last focused editor shows.
 */
export async function recentFiles(window: WindowTarget, roots: readonly string[]): Promise<RecentFile[]> {
  const info = await windows.get(window);
  return recentIn(roots, info?.statusView ? await fileOf(info.statusView) : null);
}

/** The recent files matching `query` on their path, best first. */
export async function matchingRecent(
  recent: readonly RecentFile[],
  query: string,
): Promise<{ file: RecentFile; ranges: readonly (readonly [number, number])[] }[]> {
  const matches = await completion.match(query, recent.map((file) => file.path));
  return matches.map((match) => ({ file: recent[match.index]!, ranges: match.ranges }));
}
