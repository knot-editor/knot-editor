// The toolbar's project widget, the window title, and the toolbar tint: each
// window shows the project it is bound to, as that window's own values. The
// widget is a colored badge with the project's initials and its name; a
// click opens the project picker. A window bound to no project shows the
// application's name and logo, which also open the picker.
import { icons, windows, workbench } from "knot";
import type { StatusItemOptions } from "knot";
import { colorKey, colorOf, displayName, initials, projectById } from "./registry.js";
import type { ProjectsState } from "./state.js";

export const OPEN_COMMAND = "projects.open";

// The application's logo, in its own colors.
const LOGO = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 250 250"><rect width="250" height="250" rx="46" fill="#d4dd7d"/><path d="M70 48 H164 L194 78 V205 H70 Z M164 49 V78 H194" fill="none" stroke="#493b35" stroke-width="11" stroke-linejoin="round"/><path d="M125 124 C138 139 145 145 160 142 C170 139 173 128 181 128" fill="none" stroke="#1c5e34" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/><path d="M125 124 C128 128 131 132 134 135" fill="none" stroke="#d4dd7d" stroke-width="17"/><path d="M89 145 H110 C124 145 129 128 136 116 C150 104 149 88 131 88 C112 88 109 110 125 124" fill="none" stroke="#1c5e34" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/><path d="M91 172 H143" fill="none" stroke="#493b35" stroke-width="9" stroke-linecap="round"/></svg>';

// The shared value is what a window bound to no project shows.
const FALLBACK: StatusItemOptions = {
  text: "Knot",
  icon: "toolbar.logo",
  tooltip: "Projects",
  command: { name: OPEN_COMMAND },
  placement: "toolbar",
};

export async function registerToolbar(state: ProjectsState) {
  await icons.define("toolbar.project", { lucide: "folder" });
  await icons.define("toolbar.logo", { svg: LOGO, color: "original" });
  const item = await workbench.registerStatusItem("project", FALLBACK);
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
