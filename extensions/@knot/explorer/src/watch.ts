// Live updates: the file index's change feed of each root that a window
// shows, and the refresh of the loaded folders a batch of changes touches.
import { files, uris, windows } from "knot";
import type { WindowTarget } from "knot";
import { folderOf, parseRowId, rowId } from "./rows.js";
import { brokenChains, chainParents } from "./chains.js";
import type { ExplorerState } from "./state.js";

/** Reload the loaded folders of `root` that contain a changed entry, and the
 * rows above a chain the change splits or extends. A batch naming the root
 * itself means events were lost, so every loaded folder of the root reloads. */
export async function refreshChanged(state: ExplorerState, root: string, changed: readonly string[]) {
  const view = state.view;
  if (view === null) return;
  const rescan = changed.some((uri) => uris.trim(uri) === uris.trim(root));
  const parents = new Set(changed.map(folderOf));
  for (const [window, ids] of state.loaded) {
    for (const id of ids) {
      const folder = parseRowId(id).uri;
      if (!uris.contains(root, folder) || !(rescan || parents.has(uris.trim(folder)))) continue;
      await view.invalidate(id, window).catch(() => {});
    }
  }
  if (rescan) return;
  for (const { window, id } of await brokenChains(state, parents)) {
    await view.invalidate(id, window).catch(() => {});
  }
}

/** Reload the row of `folder` under `root` and the rows above the chains
 * through it, after an operation changed what it holds. */
export async function refreshFolder(state: ExplorerState, window: WindowTarget, root: string, folder: string) {
  const view = state.view;
  if (view === null) return;
  for (const id of [rowId(root, uris.trim(folder)), ...chainParents(state, window, folder)]) {
    await view.invalidate(id, window).catch(() => {});
  }
}

/** Reload every loaded folder, after a setting changed what they show. */
export async function refreshAll(state: ExplorerState) {
  const view = state.view;
  if (view === null) return;
  state.chains.clear();
  for (const [window, ids] of state.loaded) {
    for (const id of ids) await view.invalidate(id, window).catch(() => {});
  }
}

/** Follow the index feed of exactly the roots some window shows. */
export async function syncWatches(state: ExplorerState) {
  const wanted = new Set<string>();
  for (const window of await windows.list()) {
    for (const root of window.workspace.roots) wanted.add(root.uri);
  }
  for (const [uri, watch] of [...state.watches]) {
    if (wanted.has(uri)) continue;
    state.watches.delete(uri);
    await watch[Symbol.asyncDispose]();
  }
  for (const uri of wanted) {
    if (state.watches.has(uri)) continue;
    try {
      state.watches.set(
        uri,
        await files.onIndexChanged(uri, (changed) => refreshChanged(state, uri, changed)),
      );
    } catch {
      // A root the index does not follow is browsed without live updates.
    }
  }
}
