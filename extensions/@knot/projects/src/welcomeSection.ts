// The Recent Projects section of the welcome surface: the projects other than
// the window's own, most recently opened first, each opening as the picker's
// Enter does.
import { files } from "knot";
import { displayName, rootsPath, sameRoots, type Project, type Registry } from "./registry.js";

export const SECTION = "recent-projects";
export const TITLE = "Recent Projects";
/** The command a row runs, with `{ id }`. */
export const OPEN_PROJECT = "projects.open-project";

/** Whether every root of the project still exists. */
async function exists(project: Project) {
  for (const root of project.roots) {
    try {
      if ((await files.stat(root)) === null) return false;
    } catch {
      // A root that cannot be checked is treated as present.
    }
  }
  return true;
}

/** At most `limit` rows for a window with these `roots`. */
export async function welcomeRows(registry: Registry, roots: readonly string[], limit: number) {
  const others = registry.projects
    .map((project, index) => ({ project, index }))
    .filter(({ project }) => project.roots.length > 0 && !sameRoots(project.roots, roots))
    .sort((a, b) => (b.project.lastOpenedAt ?? -1) - (a.project.lastOpenedAt ?? -1) || a.index - b.index);
  const rows = [];
  for (const { project } of others) {
    if (rows.length >= limit) break;
    if (!(await exists(project))) continue;
    rows.push({
      label: displayName(project),
      detail: rootsPath(project),
      icon: { folder: displayName(project) },
      command: OPEN_PROJECT,
      arguments: { id: project.id },
    });
  }
  return rows;
}
