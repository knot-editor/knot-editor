// The bundled start surface: a tree of sections shown in the empty center of
// every window, rebuilt when the settings change.
import { commands, icons, settings, workbench } from "knot";
import type { CompositeGroup, ViewRegistration } from "knot";
import { orderSections, RUN, treeItems } from "./sections.js";
import type { Section } from "./sections.js";
import { COMMANDS, defineSettings, SECTIONS } from "./settings.js";

export const TREE_ID = "start.tree";
export const VIEW_ID = "start.surface";

/** The icon of the commands the start surface knows; others show none. */
const ICONS: Record<string, string> = {
  "workspace.search-everywhere": "start.search",
  "workbench.show-command-palette": "start.palette",
  "file.new": "file",
  "file.open": "folder",
  "projects.open": "folder",
  "terminal.new-in-center": "terminal",
};

const TAGLINE = "A programmable editor, native to the core.";

async function commandsSection(): Promise<Section> {
  const names = (await settings.get(COMMANDS)) ?? [];
  const known = new Map((await commands.list()).map((info) => [info.name, info]));
  const rows = names.flatMap((name) => {
    const info = known.get(name);
    if (info === undefined) return [];
    return [{ label: info.title, description: null, key: info.key, icon: ICONS[name], command: name }];
  });
  return { id: "commands", title: "Commands", rows };
}

async function sectionsOf(): Promise<Section[]> {
  return orderSections([await commandsSection()], (await settings.get(SECTIONS)) ?? []);
}

/** A centered column: a large light title, a muted tagline, and the sections'
 * tree, which arrows walk through without dividers. */
function surfaceLayout(tree: ViewRegistration): CompositeGroup {
  return {
    type: "column",
    maxWidth: 640,
    dividers: false,
    navigation: "continuous",
    children: [
      { type: "controls", items: [{ type: "label", text: " ", size: 2.4 }] },
      { type: "controls", items: [{ type: "label", text: "Knot", size: 2.4, fontWeight: 300, color: "text" }] },
      { type: "controls", items: [{ type: "label", text: TAGLINE, fontWeight: 400 }] },
      { type: "tree", view: tree, size: "fit" },
    ],
  };
}

export async function start() {
  await defineSettings();
  await icons.define("start.search", { lucide: "search" });
  await icons.define("start.palette", { lucide: "command" });
  const tree: ViewRegistration = await workbench.registerView({
    id: TREE_ID,
    title: "Start",
    embedded: true,
    content: {
      kind: "tree",
      density: "comfortable",
      provider: { getChildren: async (parentId) => treeItems(await sectionsOf(), parentId) },
    },
  });
  const surface = await workbench.registerView({
    id: VIEW_ID,
    title: "Start",
    content: { kind: "layout" },
    placement: { location: "emptyCenter" },
  });
  await commands.register(
    RUN,
    async ({ arguments: args }) => {
      const { command, arguments: commandArguments } = (args as { arguments: { command: string; arguments: never } })
        .arguments;
      await commands.invoke(command, commandArguments);
    },
    { palette: false },
  );
  const invalidate = async () => {
    await tree.invalidate(null).catch(() => {});
  };
  await settings.observe(COMMANDS, invalidate);
  await settings.observe(SECTIONS, invalidate);
  await surface.update({ layout: surfaceLayout(tree) });
}
