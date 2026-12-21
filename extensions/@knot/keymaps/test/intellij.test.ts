import assert from "node:assert/strict";
import { test } from "node:test";
import type { Bindings } from "../src/preset.js";
import { intellijPreset } from "../src/intellij.js";

const binding = (key: string, command: string, view: string | null = null) => ({
  key,
  command: { name: command, arguments: null },
  view,
  context: null,
});

const base: Bindings = [
  binding("cmd-d", "vcs.showChanges", "editor"),
  binding("ctrl-d", "vcs.showChanges", "editor"),
  binding("cmd-shift-o", "editor.go-to-symbol", "editor"),
  binding("cmd-p", "workspace.go-to-file"),
  binding("cmd-=", "workbench.zoom-in"),
  binding("ctrl-y", "editor.redo"),
  binding("ctrl-1", "builtin.explorer.toggle"),
  binding("alt-1", "workbench.go-to-tab-1"),
  binding("cmd-s", "file.save"),
  binding("cmd-[", "workbench.back"),
  binding("ctrl-[", "workbench.back"),
];

function commandOf(bindings: readonly { key: string; command: unknown; view?: string | null }[], key: string, view: string | null = null) {
  const found = bindings.filter((candidate) => candidate.key === key && (candidate.view ?? null) === view);
  assert.ok(found.length <= 1, `${key} is bound more than once`);
  const command = found[0]?.command;
  return typeof command === "string" ? command : (command as { name: string } | null | undefined)?.name ?? null;
}

test("every platform binds double Shift to Search Everywhere", () => {
  for (const platform of ["macos", "windows", "linux"] as const) {
    assert.equal(commandOf(intellijPreset(base, platform).bindings, "shift shift"), "workspace.search-everywhere");
  }
});

test("macOS follows IntelliJ's macOS keymap", () => {
  const { name, bindings } = intellijPreset(base, "macos");
  assert.equal(name, "intellij");
  assert.equal(commandOf(bindings, "cmd-d", "editor"), "editor.copy-lines-down");
  assert.equal(commandOf(bindings, "cmd-shift-o"), "workspace.go-to-file");
  assert.equal(commandOf(bindings, "cmd-shift-o", "editor"), null);
  assert.equal(commandOf(bindings, "cmd-alt-o", "editor"), "editor.go-to-symbol");
  assert.equal(commandOf(bindings, "cmd-shift-d", "editor"), "vcs.showChanges");
  assert.equal(commandOf(bindings, "cmd-p"), null);
  assert.equal(commandOf(bindings, "cmd-="), null);
  assert.equal(commandOf(bindings, "cmd-=", "editor"), "editor.unfold");
  assert.equal(commandOf(bindings, "cmd-s"), "file.save");
});

test("IntelliJ keeps the Knot Back keys and adds its own arrows", () => {
  const mac = intellijPreset(base, "macos").bindings;
  assert.equal(commandOf(mac, "cmd-["), "workbench.back");
  assert.equal(commandOf(mac, "cmd-alt-left"), "workbench.back");
  assert.equal(commandOf(mac, "cmd-alt-right"), "workbench.forward");
  for (const platform of ["windows", "linux"] as const) {
    const { bindings } = intellijPreset(base, platform);
    assert.equal(commandOf(bindings, "ctrl-["), "workbench.back");
    assert.equal(commandOf(bindings, "ctrl-alt-left"), "workbench.back");
    assert.equal(commandOf(bindings, "ctrl-alt-right"), "workbench.forward");
  }
});

test("Windows and Linux follow IntelliJ's default keymap", () => {
  for (const platform of ["windows", "linux"] as const) {
    const { bindings } = intellijPreset(base, platform);
    assert.equal(commandOf(bindings, "ctrl-d", "editor"), "editor.copy-lines-down");
    assert.equal(commandOf(bindings, "ctrl-y"), null);
    assert.equal(commandOf(bindings, "ctrl-y", "editor"), "editor.delete-lines");
    assert.equal(commandOf(bindings, "ctrl-shift-n"), "workspace.go-to-file");
    assert.equal(commandOf(bindings, "ctrl-1"), null);
    assert.equal(commandOf(bindings, "alt-1"), "builtin.explorer.toggle");
    assert.equal(commandOf(bindings, "alt-right"), "workbench.next-tab");
  }
});

test("IntelliJ's Extend and Shrink Selection keys", () => {
  const mac = intellijPreset(base, "macos").bindings;
  assert.equal(commandOf(mac, "alt-up", "editor"), "editor.expand-selection");
  assert.equal(commandOf(mac, "alt-down", "editor"), "editor.shrink-selection");
  for (const platform of ["windows", "linux"] as const) {
    const { bindings } = intellijPreset(base, platform);
    assert.equal(commandOf(bindings, "ctrl-w", "editor"), "editor.expand-selection");
    assert.equal(commandOf(bindings, "ctrl-shift-w", "editor"), "editor.shrink-selection");
  }
});
