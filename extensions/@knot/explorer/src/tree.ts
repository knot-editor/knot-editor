import { icons, workbench, workspaces } from "knot";
import { followChain } from "../../../lib/tree/src/compact.js";
import { chainEntry, chainLister, recordChain, visibleEntries } from "./chains.js";
import { DROP, NEW_FILE, NEW_FOLDER } from "./rows.js";
import { entryItem, compareEntries, openFolderItem, parseRowId, rootItem, VIEW_ID } from "./rows.js";
import { loadedIn, type ExplorerState } from "./state.js";

/** Registers the explorer tree, shown in the left dock. */
export async function registerTree(state: ExplorerState) {
  await icons.define("explorer.new-file", { lucide: "file-plus" });
  await icons.define("explorer.new-folder", { lucide: "folder-plus" });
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
          const list = await chainLister();
          const entries = (await visibleEntries(uri)).sort(compareEntries);
          return Promise.all(
            entries.map(async (entry) => {
              const start = chainEntry(entry);
              if (list === null || !start.folder) return entryItem(root, entry);
              const chain = await followChain(start, list);
              recordChain(state, context.window, parentId, chain.folders);
              return entryItem(root, entry, chain.folders.length > 1 ? chain : null);
            }),
          );
        },
      },
    },
    drop: DROP,
    placement: { location: "leftTop", order: 0 },
    actions: [
      { label: "New File", icon: "explorer.new-file", command: NEW_FILE },
      { label: "New Folder", icon: "explorer.new-folder", command: NEW_FOLDER },
    ],
  });
}
