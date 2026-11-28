// The Projects picker: the rows and actions it shows, as pure functions over
// the registry, the window bindings, and the missing roots.
import type { PickerAction, PickerItem, PickerSection, WindowTarget } from "knot";
import {
  colorKey,
  colorOf,
  displayName,
  initials,
  rootsPath,
  type Project,
  type Registry,
} from "./registry.js";

export const OPEN_FOLDER = "open-folder";

export const SECTIONS: readonly PickerSection[] = [
  { id: "open", label: "Open" },
  { id: "recent", label: "Recent" },
  { id: "folder" },
];

export const ACTIONS: readonly PickerAction[] = [
  { id: "open", label: "Open in This Window" },
  { id: "focus", label: "Focus Window" },
  { id: "new-window", label: "Open in New Window" },
  { id: "rename", label: "Rename…" },
  { id: "color", label: "Change Color…" },
  { id: "forget", label: "Forget…" },
];

export type PickerInput = {
  registry: Registry;
  /** The project of each bound window. */
  bindings: ReadonlyMap<WindowTarget, string>;
  /** The windows, in window order. */
  windows: readonly WindowTarget[];
  /** The window the picker was opened in. */
  origin: WindowTarget;
  /** Projects whose roots no longer exist. */
  missing: ReadonlySet<string>;
};

/** A project's badge: its initials on its color. */
export function badgeOf(project: Project, color = colorOf(project)) {
  return { text: initials(displayName(project)), color: colorKey(color) };
}

/** The projects with a window, in window order, then the rest by recency. */
export function projectRows(input: PickerInput): PickerItem[] {
  const { registry, bindings, windows, origin, missing } = input;
  const open: Project[] = [];
  for (const window of windows) {
    const id = bindings.get(window);
    const project = registry.projects.find((candidate) => candidate.id === id);
    if (project !== undefined && !open.includes(project)) open.push(project);
  }
  const current = bindings.get(origin) ?? null;
  const recent = registry.projects
    .filter((project) => !open.includes(project))
    .map((project, index) => ({ project, index }))
    .sort((a, b) => (b.project.lastOpenedAt ?? -1) - (a.project.lastOpenedAt ?? -1) || a.index - b.index)
    .map(({ project }) => project);
  const row = (project: Project, section: "open" | "recent"): PickerItem => {
    const isCurrent = project.id === current;
    const gone = missing.has(project.id);
    const actions = gone
      ? ["rename", "forget"]
      : [isCurrent ? null : section === "open" ? "focus" : "open", "new-window", "rename", "color", "forget"]
          .filter((action) => action !== null);
    return {
      id: project.id,
      label: displayName(project),
      detail: rootsPath(project),
      ...(missing.has(project.id) ? { description: "missing" } : isCurrent ? { description: "current window" } : {}),
      badge: badgeOf(project),
      section,
      ...(gone ? { disabled: true } : {}),
      actions,
    };
  };
  return [
    ...open.map((project) => row(project, "open")),
    ...recent.map((project) => row(project, "recent")),
    { id: OPEN_FOLDER, label: "Open Folder…", icon: "folder", section: "folder" },
  ];
}

/** The ten colors as rows, each previewing the project's badge in it. */
export function colorRows(project: Project): PickerItem[] {
  const current = colorOf(project);
  return Array.from({ length: 10 }, (_, index) => ({
    id: String(index),
    label: `Color ${index + 1}`,
    ...(index === current ? { description: "current", selected: true } : {}),
    badge: badgeOf(project, index),
  }));
}
