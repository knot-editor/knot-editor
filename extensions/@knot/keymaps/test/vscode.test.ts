import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { keymaps, settings } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { RECORD_KEY } from "../src/selection.js";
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
  binding("cmd-[", "workbench.back"),
  binding("cmd-]", "workbench.forward"),
  binding("ctrl-[", "workbench.back"),
  binding("ctrl-]", "workbench.forward"),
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

test("VS Code's hunk keys replace IntelliJ's in editors and in diffs", () => {
  const knot: Bindings = [
    binding("f7", "vcs.nextHunk", "editor"),
    binding("shift-f7", "vcs.previousHunk", "editor"),
    binding("f7", "diff.nextHunk", "editor", "diff"),
    binding("shift-f7", "diff.previousHunk", "editor", "diff"),
  ];
  for (const platform of ["macos", "windows", "linux"] as const) {
    const hunks = vscodePreset(knot, platform).bindings.filter(({ key }) => /f[57]$/.test(key));
    assert.deepEqual(hunks.map(({ key, command, context }) => [key, command, context]), [
      ["alt-f5", "vcs.nextHunk", null],
      ["shift-alt-f5", "vcs.previousHunk", null],
      ["alt-f5", "diff.nextHunk", "diff"],
      ["shift-alt-f5", "diff.previousHunk", "diff"],
    ]);
  }
});

test("a binding with a key context stays when an entry replaces its key elsewhere", () => {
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

test("Outdent and Indent return to the bracket keys and Back and Forward move", () => {
  for (const [platform, mod] of [["macos", "cmd"], ["windows", "ctrl"], ["linux", "ctrl"]] as const) {
    const { bindings } = vscodePreset(base, platform);
    assert.equal(commandOf(bindings, `${mod}-[`), null);
    assert.equal(commandOf(bindings, `${mod}-]`), null);
    assert.equal(commandOf(bindings, `${mod}-[`, "editor"), "editor.outdent-lines");
    assert.equal(commandOf(bindings, `${mod}-]`, "editor"), "editor.indent-lines");
  }
  const mac = vscodePreset(base, "macos").bindings;
  assert.equal(commandOf(mac, "ctrl--"), "workbench.back");
  assert.equal(commandOf(mac, "ctrl-shift--"), "workbench.forward");
  for (const platform of ["windows", "linux"] as const) {
    const { bindings } = vscodePreset(base, platform);
    assert.equal(commandOf(bindings, "alt-left"), "workbench.back");
    assert.equal(commandOf(bindings, "alt-right"), "workbench.forward");
  }
});

beforeEach(() => {
  host.reset();
  host.openWindow();
});

test("starting registers the vscode preset derived from the Knot preset", async () => {
  host.setKnotKeymapPreset([
    { key: "cmd-d", command: "vcs.showChanges", view: "editor" },
    { key: "cmd-s", command: "file.save" },
  ]);
  await start();
  assert.deepEqual(await keymaps.listPresets(), [
    { name: "intellij", title: "IntelliJ IDEA" },
    { name: "knot", title: "Knot" },
    { name: "vscode", title: "VS Code" },
  ]);
  const preset = await keymaps.getPreset("vscode");
  assert.equal(commandOf(preset?.bindings ?? [], "cmd-d", "editor"), null);
  assert.equal(commandOf(preset?.bindings ?? [], "cmd-s"), "file.save");
});

const PRESET = "keymap.preset";

async function restart() {
  const records = host.records();
  host.reset();
  host.openWindow();
  host.setKnotKeymapPreset([]);
  for (const [key, value] of Object.entries(records)) host.setRecord(key, value);
  await start();
}

test("selecting a preset sets the setting, marks the current one, and survives a restart", async () => {
  host.setKnotKeymapPreset([]);
  await start();
  host.answer("showPicker", { kind: "selected", id: "vscode" });
  await host.run("keymaps.select-preset");

  assert.equal(await settings.get(PRESET), "vscode");
  const [prompt] = host.prompts();
  const items = (prompt?.options as { items: { id: string; selected: boolean }[] }).items;
  assert.deepEqual(items.map((item) => [item.id, item.selected]), [["intellij", false], ["knot", true], ["vscode", false]]);
  assert.deepEqual(host.record(RECORD_KEY), { preset: "vscode" });

  await restart();
  assert.equal(await settings.get(PRESET), "vscode");
});

test("dismissing the picker changes nothing", async () => {
  host.setKnotKeymapPreset([]);
  await start();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("keymaps.select-preset");

  assert.equal(await settings.get(PRESET), "knot");
  assert.equal(host.record(RECORD_KEY), undefined);
});

test("an unreadable record keeps the default", async () => {
  host.setKnotKeymapPreset([]);
  host.setRecord(RECORD_KEY, { preset: 4 });
  await start();
  assert.equal(await settings.get(PRESET), "knot");
});

test("VS Code's Move Lines, Copy Lines, and Expand and Shrink Selection keys replace IntelliJ's", () => {
  const knot: Bindings = [
    binding("alt-up", "editor.expand-selection", "editor"),
    binding("shift-alt-up", "editor.move-lines-up", "editor"),
    binding("ctrl-w", "editor.expand-selection", "editor"),
    binding("ctrl-w", "workbench.close-tab"),
  ];
  const mac = vscodePreset(knot, "macos").bindings;
  assert.equal(commandOf(mac, "alt-up", "editor"), "editor.move-lines-up");
  assert.equal(commandOf(mac, "shift-alt-up", "editor"), "editor.copy-lines-up");
  assert.equal(commandOf(mac, "ctrl-shift-cmd-right", "editor"), "editor.expand-selection");
  for (const platform of ["windows", "linux"] as const) {
    const { bindings } = vscodePreset(knot, platform);
    assert.equal(commandOf(bindings, "ctrl-w", "editor"), null);
    assert.equal(commandOf(bindings, "ctrl-w"), "workbench.close-tab");
    assert.equal(commandOf(bindings, "shift-alt-right", "editor"), "editor.expand-selection");
  }
  const linux = vscodePreset(knot, "linux").bindings;
  assert.equal(commandOf(linux, "shift-alt-up", "editor"), null);
  assert.equal(commandOf(linux, "ctrl-shift-alt-up", "editor"), "editor.copy-lines-up");
});
