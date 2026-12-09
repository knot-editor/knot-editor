import { settings } from "knot";

declare module "knot" {
  interface Settings {
    /** The commands of the start surface's Commands section, in order. */
    "start.commands": readonly string[];
    /** The order of the start surface's sections, by ID. */
    "start.sections": readonly string[];
  }
}

export const COMMANDS = "start.commands";
export const SECTIONS = "start.sections";

export const DEFAULT_COMMANDS = [
  "workspace.search-everywhere",
  "file.new",
  "file.open",
  "projects.open",
  "search.find-in-files",
  "terminal.new-in-center",
  "workbench.show-command-palette",
];

export async function defineSettings() {
  await settings.define({
    key: COMMANDS,
    type: "strings",
    default: DEFAULT_COMMANDS,
    description: "The command names the start surface lists under Commands. Unknown names are left out.",
  });
  await settings.define({
    key: SECTIONS,
    type: "strings",
    default: ["commands"],
    description: "The order of the start surface's sections, by ID. Sections it does not list follow the listed ones.",
  });
}
