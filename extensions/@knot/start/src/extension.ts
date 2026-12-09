// The bundled start surface: a read-only Markdown buffer per window, shown in
// the empty center, rebuilt when the settings change.
import { buffers, commands, settings, windows, workbench } from "knot";
import type { ExtensionBuffer, ViewRegistration, WindowInfo, WindowTarget } from "knot";
import { orderSections, render } from "./sections.js";
import type { Section } from "./sections.js";
import { COMMANDS, defineSettings, SECTIONS } from "./settings.js";

export const VIEW_ID = "start.surface";

/** The buffer each window's surface shows. */
const surfaces = new Map<WindowTarget, ExtensionBuffer>();
let view: ViewRegistration | null = null;

function isGone(error: unknown) {
  const code = (error as { code?: string }).code;
  return code === "InvalidTarget" || code === "BufferClosed" || code === "ViewNotFound" || code === "Cancelled";
}

async function commandsSection(): Promise<Section> {
  const names = (await settings.get(COMMANDS)) ?? [];
  const known = new Map((await commands.list()).map((info) => [info.name, info]));
  const rows = names.flatMap((name) => {
    const info = known.get(name);
    return info === undefined ? [] : [{ label: info.title, detail: info.key, command: name }];
  });
  return { id: "commands", title: "Commands", rows };
}

async function sectionsOf(): Promise<Section[]> {
  return orderSections([await commandsSection()], (await settings.get(SECTIONS)) ?? []);
}

async function fill(buffer: ExtensionBuffer) {
  const { text, actions } = render(await sectionsOf());
  await buffer.setText(text, { lineActions: actions });
}

async function attach(window: WindowTarget) {
  if (view === null || surfaces.has(window)) return;
  const buffer = await buffers.create({ readOnly: true });
  surfaces.set(window, buffer);
  try {
    await fill(buffer);
    await view.update(
      { layout: { type: "column", children: [{ type: "editor", key: "start", buffer, gutter: false }] } },
      { window },
    );
  } catch (error) {
    surfaces.delete(window);
    await buffer[Symbol.asyncDispose]();
    if (!isGone(error)) throw error;
  }
}

async function detach(window: WindowTarget) {
  const buffer = surfaces.get(window);
  surfaces.delete(window);
  try {
    await buffer?.[Symbol.asyncDispose]();
  } catch {
    // Already ended with its window.
  }
}

async function refreshAll() {
  for (const [window, buffer] of [...surfaces]) {
    await fill(buffer).catch(async (error) => {
      if (!isGone(error)) throw error;
      await detach(window);
    });
  }
}

export async function start() {
  surfaces.clear();
  await defineSettings();
  view = await workbench.registerView({
    id: VIEW_ID,
    title: "Start",
    content: { kind: "layout" },
    placement: { location: "emptyCenter" },
  });
  await settings.observe(COMMANDS, refreshAll);
  await settings.observe(SECTIONS, refreshAll);
  await workbench.observe(async (event) => {
    if (event.type === "windowOpened") await attach(event.window.target);
    else if (event.type === "windowClosed") await detach(event.window);
  });
  for (const window of await windows.list()) await attach((window as WindowInfo).target);
}
