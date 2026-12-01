// Compact folders: which folders a window's rows join, and the chains each
// loaded folder built, so a change inside a chain reloads the row above it.
import { files, settings } from "knot";
import type { FileEntry, WindowTarget } from "knot";
import type { ChainEntry } from "../../../lib/tree/src/compact.js";
import { trimmed } from "./rows.js";
import { COMPACT_FOLDERS, SHOW_IGNORED } from "./settings.js";
import type { ExplorerState } from "./state.js";

export type Lister = (uri: string) => Promise<readonly ChainEntry[]>;

/** The entries of a folder that the tree shows. */
export async function visibleEntries(uri: string): Promise<FileEntry[]> {
  const showIgnored = (await settings.get(SHOW_IGNORED)) ?? true;
  return (await files.list(uri)).filter((entry) => showIgnored || !entry.ignored);
}

/** An entry as a chain sees it: ignored folders are never followed. */
export function chainEntry(entry: FileEntry): ChainEntry {
  return { uri: trimmed(entry.uri), name: entry.name, folder: entry.kind === "directory" && !entry.ignored };
}

async function listChains(uri: string): Promise<readonly ChainEntry[]> {
  return (await visibleEntries(uri)).map(chainEntry);
}

/** The folder lister chains follow, or null when compact folders are off. */
export async function chainLister(): Promise<Lister | null> {
  return ((await settings.get(COMPACT_FOLDERS)) ?? true) ? listChains : null;
}

/** The folder a chain continues into from a folder with `entries`, or null. */
export function nextFolder(entries: readonly ChainEntry[]): string | null {
  return entries.length === 1 && entries[0]!.folder ? entries[0]!.uri : null;
}

function linksIn(state: ExplorerState, window: WindowTarget) {
  let links = state.chains.get(window);
  if (links === undefined) {
    links = new Map();
    state.chains.set(window, links);
  }
  return links;
}

/** Records that the row `parent` built a chain through `folders`. */
export function recordChain(state: ExplorerState, window: WindowTarget, parent: string, folders: readonly ChainEntry[]) {
  const links = linksIn(state, window);
  folders.forEach((folder, index) => {
    const next = folders[index + 1]?.uri ?? null;
    const link = links.get(folder.uri);
    if (link === undefined) links.set(folder.uri, { parents: new Set([parent]), next });
    else {
      link.parents.add(parent);
      link.next = next;
    }
  });
}

/** The rows that built a chain through `folder` in `window`. */
export function chainParents(state: ExplorerState, window: WindowTarget, folder: string): readonly string[] {
  return [...(state.chains.get(window)?.get(trimmed(folder))?.parents ?? [])];
}

/** The rows whose chains a change inside `folders` split or extend: those
 * where a folder's listing no longer continues the chain as it did. */
export async function brokenChains(state: ExplorerState, folders: Iterable<string>) {
  const broken: { window: WindowTarget; id: string }[] = [];
  const listings = new Map<string, Promise<string | null>>();
  const next = (folder: string) => {
    let listing = listings.get(folder);
    if (listing === undefined) {
      listing = listChains(folder).then(nextFolder, () => null);
      listings.set(folder, listing);
    }
    return listing;
  };
  for (const [window, links] of state.chains) {
    for (const folder of folders) {
      const link = links.get(trimmed(folder));
      if (link === undefined || (await next(trimmed(folder))) === link.next) continue;
      for (const id of link.parents) broken.push({ window, id });
    }
  }
  return broken;
}
