// The explorer's entry in the menu of a tab or another tree's row that
// stands for a file: it reveals that file.
import { menus } from "knot";
import type { MenuItemOptions } from "knot";
import { REVEAL_ACTIVE, VIEW_ID } from "./rows.js";

/** Beside the file manager entry. */
const RESOURCE_ITEMS: readonly MenuItemOptions[] = [
  { command: REVEAL_ACTIVE, when: ["resource:file", `!view:${VIEW_ID}`], group: "1_reveal", order: 1 },
];

export async function registerMenus() {
  for (const item of RESOURCE_ITEMS) await menus.add("resource", item);
}
