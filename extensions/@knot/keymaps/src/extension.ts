// Keymap preset selection.
import { commands } from "knot";
import { restore, select } from "./selection.js";

export async function start() {
  await restore();
  await commands.register("keymaps.select-preset", select, {
    title: "Select Keymap Preset…",
    keywords: ["keybindings", "shortcuts", "vscode", "intellij"],
    description: "Choose the keymap preset.",
  });
}
