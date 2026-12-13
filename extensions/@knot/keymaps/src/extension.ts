// Presets derive from the native Knot preset, so movement, editing,
// completion, and picker keys stay shared.
import { commands, keymaps, platform } from "knot";
import { restore, select } from "./selection.js";
import { intellijPreset } from "./intellij.js";
import { vscodePreset } from "./vscode.js";

export async function start() {
  const knot = await keymaps.getPreset("knot");
  if (knot === null) throw new Error("the knot keymap preset is missing");
  await keymaps.registerPreset(vscodePreset(knot.bindings, platform));
  await keymaps.registerPreset(intellijPreset(knot.bindings, platform));
  await restore();
  await commands.register("keymaps.select-preset", select, {
    title: "Select Keymap Preset…",
    keywords: ["keybindings", "shortcuts", "vscode", "intellij"],
    description: "Choose the keymap preset.",
  });
}
