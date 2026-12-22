// The welcome surface's rows: a group per section, and a row per entry that
// runs a command.
import type { IconRef, JsonValue, TreeItem } from "knot";

/** The package command every row runs; it invokes the row's own command. */
export const RUN = "welcome.run";

/** One row: a label, a muted description, the key binding shown at its right as chips, an
 * icon, and the command it runs. */
export type Row = {
  label: string;
  description: string | null;
  key: string | null;
  icon?: IconRef | undefined;
  pills?: readonly { text: string; color: string }[] | undefined;
  command: string;
  arguments?: JsonValue;
};

export type Section = { id: string; title: string; rows: readonly Row[] };

/** The sections in the order of `order`, the ones it does not list following
 * in their own order. Sections without rows are left out. */
export function orderSections(sections: readonly Section[], order: readonly string[]): Section[] {
  const listed = order.flatMap((id) => sections.filter((section) => section.id === id));
  const rest = sections.filter((section) => !order.includes(section.id));
  return [...listed, ...rest].filter((section) => section.rows.length > 0);
}

/** The row that names the window's project, from its first root's URI: the
 * folder's name, with its path muted. Null for a window with no root. */
export function projectItem(roots: readonly string[]): TreeItem | null {
  const root = roots[0];
  if (root === undefined) return null;
  const path = decodeURIComponent(root.replace(/^file:\/\//, "")).replace(/\/+$/, "");
  return {
    id: "project/root",
    label: path.slice(path.lastIndexOf("/") + 1) || path,
    description: path,
    bold: true,
    collapsibleState: "none",
    selectable: false,
  };
}

/** The children of `parentId` in the tree of `sections`; null asks for the
 * window's "Current Project" group, if it has a project, then the section
 * groups. */
export function treeItems(sections: readonly Section[], parentId: string | null, project: TreeItem | null = null): TreeItem[] {
  if (parentId === null) {
    const group: TreeItem = {
      id: "project",
      label: "Current Project",
      kind: "group",
      collapsibleState: "expanded",
      selectable: false,
    };
    return [...(project === null ? [] : [group]), ...sections.map((section): TreeItem => ({
      id: section.id,
      label: section.title,
      kind: "group",
      collapsibleState: "expanded",
      selectable: false,
    }))];
  }
  if (parentId === "project") return project === null ? [] : [project];
  const section = sections.find((candidate) => candidate.id === parentId);
  return (section?.rows ?? []).map((row, index) => ({
    id: `${parentId}/${index}`,
    label: row.label,
    description: row.description,
    keys: row.key,
    icon: row.icon ?? null,
    iconColor: row.icon === undefined ? null : "text.accent",
    pills: row.pills ?? [],
    collapsibleState: "none",
    command: RUN,
    arguments: { command: row.command, arguments: row.arguments ?? null },
  }));
}
