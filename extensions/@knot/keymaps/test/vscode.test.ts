import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { keymaps } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import type { Bindings } from "../src/preset.js";
import { vscodePreset } from "../src/vscode.js";

const binding = (key: string, command: string | null, view: string | null = null, context: string | null = null) => ({
  key,
  command: command === null ? null : { name: command, arguments: null },
  view,
  context,
});

const base: Bindings = [
  binding("cmd-d", "vcs.showChanges", "editor"),
  binding("ctrl-d", "vcs.showChanges", "editor"),
  binding("cmd-1", "builtin.explorer.toggle"),
  binding("ctrl-1", "builtin.explorer.toggle"),
  binding("cmd-e", "workspace.open-recent"),
  binding("ctrl-e", "workspace.open-recent"),
  binding("cmd-t", "workspace.search-everywhere"),
  binding("cmd-t", "terminal.new", "terminal"),
  binding("ctrl-q", "application.quit"),
  binding("ctrl-k o", "workbench.close-other-tabs"),
  binding("cmd-k o", "workbench.close-other-tabs"),
  binding("cmd-s", "file.save"),
  binding("enter", "editor.insert-newline", "editor"),
  binding("enter", "completion.accept", "editor", "completion"),
];

function commandOf(bindings: Bindings | readonly { key: string; command: unknown; view?: string | null }[], key: string, view: string | null = null) {
  const found = bindings.filter((candidate) => candidate.key === key && (candidate.view ?? null) === view);
  assert.ok(found.length <= 1, `${key} is bound more than once`);
  const command = found[0]?.command;
  return typeof command === "string" ? command : (command as { name: string } | null | undefined)?.name ?? null;
}

test("the preset unbinds Knot-only keys and keeps the rest", () => {
  const { bindings } = vscodePreset(base, "macos");
  assert.equal(commandOf(bindings, "cmd-d", "editor"), null);
  assert.equal(commandOf(bindings, "cmd-1"), null);
  assert.equal(commandOf(bindings, "cmd-e"), null);
  assert.equal(commandOf(bindings, "cmd-t"), null);
  assert.equal(commandOf(bindings, "cmd-t", "terminal"), "terminal.new");
  assert.equal(commandOf(bindings, "cmd-k o"), null);
  assert.equal(commandOf(bindings, "cmd-s"), "file.save");
  assert.equal(commandOf(bindings, "cmd-alt-right"), "workbench.next-tab");
});

test("a binding with a key context is never replaced", () => {
  const { bindings } = vscodePreset(base, "linux");
  assert.equal(
    bindings.find((candidate) => candidate.context === "completion")?.command,
    base[base.length - 1]?.command,
  );
});

test("Windows and Linux bind Quick Open to ctrl-e", () => {
  for (const platform of ["windows", "linux"] as const) {
    const { bindings } = vscodePreset(base, platform);
    assert.equal(commandOf(bindings, "ctrl-e"), "workspace.go-to-file");
    assert.equal(commandOf(bindings, "ctrl-d", "editor"), null);
    assert.equal(commandOf(bindings, "ctrl-1"), null);
    assert.equal(commandOf(bindings, "ctrl-k o"), null);
  }
  assert.equal(commandOf(vscodePreset(base, "windows").bindings, "ctrl-q"), null);
  assert.equal(commandOf(vscodePreset(base, "linux").bindings, "ctrl-q"), "application.quit");
});

beforeEach(() => {
  host.reset();
});

test("starting registers the vscode preset derived from the Knot preset", async () => {
  host.setKnotKeymapPreset([
    { key: "cmd-d", command: "vcs.showChanges", view: "editor" },
    { key: "cmd-s", command: "file.save" },
  ]);
  await start();
  assert.deepEqual(await keymaps.listPresets(), [
    { name: "knot", title: "Knot" },
    { name: "vscode", title: "VS Code" },
  ]);
  const preset = await keymaps.getPreset("vscode");
  assert.equal(commandOf(preset?.bindings ?? [], "cmd-d", "editor"), null);
  assert.equal(commandOf(preset?.bindings ?? [], "cmd-s"), "file.save");
});
