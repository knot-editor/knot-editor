// Presets derive from the native Knot preset, so movement, editing,
// completion, and picker keys stay shared.
import { keymaps, platform } from "knot";
import { vscodePreset } from "./vscode.js";

export async function start() {
  const knot = await keymaps.getPreset("knot");
  if (knot === null) throw new Error("the knot keymap preset is missing");
  await keymaps.registerPreset(vscodePreset(knot.bindings, platform));
}
