import { settings } from "knot";

declare module "knot" {
  interface Settings {
    /** Select the active file in the explorer whenever it changes. */
    "explorer.autoReveal": boolean;
    /** Show entries that ignore rules match, dimmed. */
    "explorer.showIgnored": boolean;
    /** Show a chain of folders that each hold only one folder as one row. */
    "explorer.compactFolders": boolean;
    /** Owned by @knot/projects: whether opening a project or folder uses a new window. */
    "projects.openInNewWindow": boolean;
  }
}

export const AUTO_REVEAL = "explorer.autoReveal";
export const SHOW_IGNORED = "explorer.showIgnored";
export const COMPACT_FOLDERS = "explorer.compactFolders";
export const OPEN_IN_NEW_WINDOW = "projects.openInNewWindow";

export async function defineSettings() {
  await settings.define({
    key: AUTO_REVEAL,
    type: "boolean",
    default: true,
    description: "Select the active file in the explorer whenever it changes.",
  });
  await settings.define({
    key: SHOW_IGNORED,
    type: "boolean",
    default: true,
    description: "Show files and folders that ignore rules match, dimmed; off hides them.",
  });
  await settings.define({
    key: COMPACT_FOLDERS,
    type: "boolean",
    default: true,
    description: "Show a chain of folders that each hold only one folder as one row, such as src/main/java.",
  });
}
