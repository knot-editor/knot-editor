import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { keymaps, settings } from "knot";
import * as host from "knot/testing";
import { start as startPackage } from "../src/extension.js";
import { RECORD_KEY } from "../src/selection.js";

beforeEach(() => {
  host.reset();
  host.openWindow();
});

/** Registers the presets these tests choose from, then starts the package. */
async function start() {
  await keymaps.registerPreset({ name: "vscode", title: "VS Code", bindings: [] });
  await keymaps.registerPreset({ name: "intellij", title: "IntelliJ IDEA", bindings: [] });
  await startPackage();
}

const PRESET = "keymap.preset";

async function restart() {
  const records = host.records();
  host.reset();
  host.openWindow();
  for (const [key, value] of Object.entries(records)) host.setRecord(key, value);
  await start();
}

test("selecting a preset sets the setting, marks the current one, and survives a restart", async () => {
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
  await start();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("keymaps.select-preset");

  assert.equal(await settings.get(PRESET), "knot");
  assert.equal(host.record(RECORD_KEY), undefined);
});

test("an unreadable record keeps the default", async () => {
  host.setRecord(RECORD_KEY, { preset: 4 });
  await start();
  assert.equal(await settings.get(PRESET), "knot");
});
