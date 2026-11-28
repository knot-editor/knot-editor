// The toolbar's project widget, the window title, and the toolbar tint: each
// window shows the project it is bound to, as that window's own values. The
// widget is a colored badge with the project's initials and its name; a
// click opens the project picker. A window bound to no project shows
// nothing.
import { icons, windows, workbench } from "knot";
import type { StatusItemOptions } from "knot";
import { colorKey, colorOf, displayName, initials, projectById } from "./registry.js";
import type { ProjectsState } from "./state.js";

export const OPEN_COMMAND = "projects.open";

// The shared value shows nothing, so a window shows the widget only where it
// sets its own.
const HIDDEN: StatusItemOptions = { text: "", placement: "toolbar" };

export async function registerToolbar(state: ProjectsState) {
  await icons.define("toolbar.project", { lucide: "folder" });
  const item = await workbench.registerStatusItem("project", HIDDEN);
  state.toolbar = {
    async sync(preview) {
      for (const window of await windows.list()) {
        const id = state.bindings.get(window.target);
        const project = id === undefined ? null : projectById(state.registry, id);
        const name = project === null ? null : displayName(project);
        const color = project === null
          ? null
          : colorKey(preview?.window === window.target ? preview.color : colorOf(project));
        await item.update(
          project === null || name === null || color === null
            ? null
            : {
                text: name,
                badge: { text: initials(name), color },
                tooltip: "Projects",
                command: { name: OPEN_COMMAND },
                placement: "toolbar",
              },
          { window: window.target },
        );
        await windows.setTitle(name, { window: window.target });
        await windows.setAccent(color, { window: window.target });
      }
    },
  };
  await state.toolbar.sync();
}
