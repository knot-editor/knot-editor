// The bundled welcome surface: a tree of sections shown in the empty center of
// every window, rebuilt when the settings change.
import { commands, icons, settings, workbench, workspaces } from "knot";
import type { CompositeGroup, ViewRegistration, WindowTarget } from "knot";
import { welcome as welcomeContract } from "./contract.js";
import { createProviders } from "./providers.js";
import { orderSections, projectItem, RUN, treeItems } from "./sections.js";
import type { Section } from "./sections.js";
import { COMMANDS, defineSettings, ROWS, SECTIONS } from "./settings.js";

export const TREE_ID = "welcome.tree";
export const VIEW_ID = "welcome.surface";

/** The icon of the commands the welcome surface knows; others show none. */
const ICONS: Record<string, string> = {
  "workspace.search-everywhere": "welcome.search",
  "workbench.show-command-palette": "welcome.palette",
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

async function rootsOf(window: WindowTarget): Promise<string[]> {
  return ((await workspaces.get(window))?.roots ?? []).map((root) => root.uri);
}

async function sectionsOf(providers: ReturnType<typeof createProviders>, window: WindowTarget): Promise<Section[]> {
  const roots = await rootsOf(window);
  const sections = [await commandsSection(), ...(await providers.pull(roots, (await settings.get(ROWS)) ?? 5))];
  return orderSections(sections, (await settings.get(SECTIONS)) ?? []);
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
      { type: "spacer", size: { pixels: 48 } },
      { type: "controls", items: [{ type: "label", text: "Knot", size: 2.4, fontWeight: 300, color: "text" }] },
      { type: "controls", items: [{ type: "label", text: TAGLINE, fontWeight: 400 }] },
      { type: "tree", view: tree, size: "fit" },
    ],
  };
}

export async function start() {
  await defineSettings();
  await icons.define("welcome.search", { lucide: "search" });
  await icons.define("welcome.palette", { lucide: "command" });
  const providers = createProviders();
  const tree: ViewRegistration = await workbench.registerView({
    id: TREE_ID,
    title: "Welcome",
    embedded: true,
    content: {
      kind: "tree",
      density: "comfortable",
      provider: { getChildren: async (parentId, { window }) =>
          treeItems(await sectionsOf(providers, window), parentId, projectItem(await rootsOf(window))),
      },
    },
  });
  const surface = await workbench.registerView({
    id: VIEW_ID,
    title: "Welcome",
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
  const invalidate = async (window?: WindowTarget) => {
    await tree.invalidate(null, window).catch(() => {});
  };
  await welcomeContract.serve({
    register: ({ id, title }) => {
      providers.register(id, title);
      return invalidate();
    },
    changed: () => invalidate(),
  });
  // Tabs opening and closing are what make recent files and projects stale.
  await workbench.observe(async (event) => {
    if (event.type === "workspaceChanged") await invalidate(event.workspace.window);
    if (event.type === "presentationsChanged") await invalidate(event.window.target);
  });
  await settings.observe(COMMANDS, () => invalidate());
  await settings.observe(SECTIONS, () => invalidate());
  await settings.observe(ROWS, () => invalidate());
  await surface.update({ layout: surfaceLayout(tree) });
}
