import { settings } from "knot";

declare module "knot" {
  interface Settings {
    /** The commands of the welcome surface's Commands section, in order. */
    "welcome.commands": readonly string[];
    /** The order of the welcome surface's sections, by ID. */
    "welcome.sections": readonly string[];
    /** How many rows each of the welcome surface's provided sections shows at most. */
    "welcome.rows": number;
  }
}

export const COMMANDS = "welcome.commands";
export const SECTIONS = "welcome.sections";
export const ROWS = "welcome.rows";

export const DEFAULT_COMMANDS = [
  "workspace.search-everywhere",
  "file.new",
  "file.open",
  "projects.open",
  "terminal.new-in-center",
  "workbench.show-command-palette",
];

export async function defineSettings() {
  await settings.define({
    key: COMMANDS,
    type: "strings",
    default: DEFAULT_COMMANDS,
    description: "The command names the welcome surface lists under Commands. Unknown names are left out.",
  });
  await settings.define({
    key: SECTIONS,
    type: "strings",
    default: ["commands"],
    description: "The order of the welcome surface's sections, by ID. Sections it does not list follow the listed ones.",
  });
  await settings.define({
    key: ROWS,
    type: "integer",
    default: 5,
    description: "The most rows the welcome surface shows in each section that other packages provide, such as Recent Files.",
  });
}
