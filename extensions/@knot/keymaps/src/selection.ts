// The preset the user chose with Select Keymap Preset. Settings are not
// persisted, so the package keeps the name in its storage and writes the
// setting again at start, where later personal config still overrides it.
import { keymaps, settings, storage, workbench } from "knot";

export const RECORD_KEY = "selection";

/** Writes the stored choice again; a missing or unreadable record keeps the
 * native default. */
export async function restore(): Promise<string | undefined> {
  let preset: unknown;
  try {
    const result = await storage.read(RECORD_KEY);
    const value = result.found ? result.value : null;
    if (value !== null && typeof value === "object" && !Array.isArray(value)) {
      preset = (value as Record<string, unknown>).preset;
    }
  } catch {
    return undefined;
  }
  if (typeof preset !== "string") return undefined;
  await settings.set("keymap.preset", preset);
  return preset;
}

/** Picks a registered preset, applies it, and stores the choice. */
export async function select(): Promise<void> {
  const current = await settings.get("keymap.preset");
  const presets = await keymaps.listPresets();
  const picked = await workbench.showPicker({
    title: "Select keymap preset",
    items: presets.map((preset) => ({
      id: preset.name,
      label: preset.title,
      selected: preset.name === current,
    })),
  });
  if (picked.kind !== "selected") return;
  await settings.set("keymap.preset", picked.id);
  await storage.write(RECORD_KEY, { preset: picked.id });
}
