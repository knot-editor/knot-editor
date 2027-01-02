import { icons, settings, uris, workbench, workspaces } from "knot";
import type { TreeAction } from "knot";
import { followChain } from "../../../lib/tree/src/compact.js";
import { chainEntry, chainLister, listChains, recordChain, visibleEntries } from "./chains.js";
import { DROP, DROP_FILES, NEW_FILE, NEW_FOLDER, OPEN_SELECTION, REVEAL_ACTIVE } from "./rows.js";
import { AUTO_REVEAL, COMPACT_FOLDERS } from "./settings.js";
import { entryItem, compareEntries, openFolderItem, parseRowId, rootItem, VIEW_ID } from "./rows.js";
import { loadedIn, type ExplorerState } from "./state.js";

export const TOGGLE_COMPACT = "explorer.toggle-compact-folders";
export const TOGGLE_AUTO_REVEAL = "explorer.toggle-auto-reveal";

/** The toolbar buttons and the options menu entries: Auto-Reveal and Compact
 * Folders are checked while their setting is on, and the Reveal button shows
 * only while auto-reveal is off. */
async function toolbar(): Promise<TreeAction[]> {
  const autoReveal = (await settings.get(AUTO_REVEAL)) ?? true;
  return [
    { label: "Auto-Reveal Active File", command: TOGGLE_AUTO_REVEAL, menuOnly: true, toggled: autoReveal },
    {
      label: "Compact Folders",
      command: TOGGLE_COMPACT,
      menuOnly: true,
      toggled: (await settings.get(COMPACT_FOLDERS)) ?? true,
    },
    { label: "New File", icon: "explorer.new-file", command: NEW_FILE },
    { label: "New Folder", icon: "explorer.new-folder", command: NEW_FOLDER },
    ...(autoReveal ? [] : [{ label: "Reveal in Explorer", icon: "explorer.reveal-active", command: REVEAL_ACTIVE }]),
  ];
}

/** Sends the toolbar again, so the Compact Folders button follows the setting. */
export async function syncToolbar(state: ExplorerState) {
  await state.view?.setActions(await toolbar());
}

/** Registers the explorer tree, shown in the left dock. */
export async function registerTree(state: ExplorerState) {
  await icons.define("explorer.new-file", { lucide: "file-plus" });
  await icons.define("explorer.new-folder", { lucide: "folder-plus" });
  await icons.define("explorer.reveal-active", { lucide: "locate-fixed" });
  await icons.define("explorer.compact-folders", { lucide: "fold-vertical" });
  state.view = await workbench.registerView({
    id: VIEW_ID,
    title: "Explorer",
    content: {
      kind: "tree",
      provider: {
        async getChildren(parentId, context) {
          if (parentId === null) {
            const roots = (await workspaces.get(context.window))?.roots ?? [];
            return roots.length === 0 ? [openFolderItem()] : roots.map(rootItem);
          }
          const { root, uri } = parseRowId(parentId);
          loadedIn(state, context.window).add(parentId);
          const list = await chainLister(state, context.window);
          const split = state.split.get(context.window);
          const entries = (await visibleEntries(uri)).sort(compareEntries);
          return Promise.all(
            entries.map(async (entry) => {
              const start = chainEntry(entry, split);
              if (list === null || !start.folder) {
                // The top of a split chain offers to join it again.
                const top = list !== null && split?.has(start.uri) && !split.has(uris.trim(uri));
                const whole = top ? await followChain({ ...start, folder: true }, listChains) : null;
                return entryItem(root, entry, null, whole !== null && whole.folders.length > 1 ? whole : null);
              }
              const chain = await followChain(start, list);
              recordChain(state, context.window, parentId, chain.folders);
              return entryItem(root, entry, chain.folders.length > 1 ? chain : null);
            }),
          );
        },
      },
    },
    drop: DROP,
    dropFiles: DROP_FILES,
    openSelection: OPEN_SELECTION,
    placement: { location: "leftTop", order: 0 },
    actions: await toolbar(),
  });
}
