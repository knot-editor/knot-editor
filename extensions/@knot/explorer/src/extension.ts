// The bundled file explorer. Every root of a window is a top-level row; folders
// load when expanded and reload when a recursive watch of their root reports a
// change, so the tree needs no private access to the application.
import { icons, settings, workbench } from "knot";
import { registerActions } from "./actions.js";
import { registerClipboard } from "./clipboard.js";
import { registerCommands } from "./commands.js";
import { registerMenus } from "./menus.js";
import { followActive, followMoved } from "./reveal.js";
import { AUTO_REVEAL, COMPACT_FOLDERS, defineSettings, SHOW_IGNORED } from "./settings.js";
import { createState } from "./state.js";
import { registerTree, syncToolbar } from "./tree.js";
import { refreshAll, syncWatches } from "./watch.js";

export async function start() {
  await defineSettings();
  await icons.define("tool.builtin.explorer", { lucide: "folder-tree" });
  const state = createState();
  await registerTree(state);
  await registerCommands(state);
  await registerActions(state);
  await registerClipboard(state);
  await registerMenus();
  await settings.observe(SHOW_IGNORED, () => refreshAll(state));
  await settings.observe(AUTO_REVEAL, () => syncToolbar(state));
  await settings.observe(COMPACT_FOLDERS, async () => {
    state.split.clear();
    await syncToolbar(state);
    await refreshAll(state);
  });
  await workbench.observe(async (event) => {
    switch (event.type) {
      case "activeTargetChanged":
        if (event.activeTarget !== null) await followActive(state, event.activeTarget);
        break;
      case "documentMoved":
        await followMoved(state, event.document);
        break;
      case "windowClosed":
        state.loaded.delete(event.window);
        state.chains.delete(event.window);
        state.split.delete(event.window);
        state.reveals.delete(event.window);
        await syncWatches(state);
        break;
      case "workspaceChanged":
        state.loaded.delete(event.workspace.window);
        state.chains.delete(event.workspace.window);
        state.split.delete(event.workspace.window);
        await state.view?.invalidate(null, event.workspace.window).catch(() => {});
        await syncWatches(state);
        break;
      case "windowOpened":
      case "launched":
        await syncWatches(state);
        break;
    }
  });
  await syncWatches(state);
}
