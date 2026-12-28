import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { settings, themes } from "knot";
import * as host from "knot/testing";
import { start as startPackage } from "../src/extension.js";
import { RECORD_KEY } from "../src/selection.js";

/** Registers the themes these tests choose from, then starts the package. */
async function start() {
  for (const [name, appearance] of [
    ["Knot Islands Dark", "dark"],
    ["Knot Islands Light", "light"],
    ["One Light", "light"],
    ["Solarized Dark", "dark"],
    ["Solarized Light", "light"],
  ] as const) {
    await themes.register({ name, appearance });
  }
  await startPackage();
}

beforeEach(() => {
  host.reset();
  host.openWindow();
});

async function selection() {
  return {
    mode: await settings.get("theme.mode"),
    dark: await settings.get("theme.dark"),
    light: await settings.get("theme.light"),
  };
}

/** Starts the package again with only its stored records, as after a restart. */
async function restart() {
  const records = host.records();
  host.reset();
  host.openWindow();
  for (const [key, value] of Object.entries(records)) host.setRecord(key, value);
  await start();
}

test("selecting a theme sets its appearance's theme and the mode", async () => {
  await start();
  host.answer("showPicker", { kind: "selected", id: "One Light" });
  await host.run("themes.select");

  assert.deepEqual(await selection(), { mode: "light", dark: "Knot Islands Dark", light: "One Light" });
  const [prompt] = host.prompts();
  const items = (prompt?.options as { items: { label: string; description: string }[] }).items;
  assert.deepEqual(
    items.filter((item) => item.label.startsWith("Knot ") || item.label === "Solarized Dark"),
    [
      { id: "Knot Islands Dark", label: "Knot Islands Dark", description: "dark, selected", selected: true },
      { id: "Knot Islands Light", label: "Knot Islands Light", description: "light, selected", selected: false },
      { id: "Solarized Dark", label: "Solarized Dark", description: "dark", selected: false },
    ],
  );
});

test("the choice survives a restart of the package", async () => {
  await start();
  host.answer("showPicker", { kind: "selected", id: "One Light" });
  await host.run("themes.select");
  await restart();

  assert.deepEqual(host.record(RECORD_KEY), { light: "One Light", mode: "light" });
  assert.deepEqual(await selection(), { mode: "light", dark: "Knot Islands Dark", light: "One Light" });
});

test("in system mode a choice keeps the mode", async () => {
  await start();
  await settings.set("theme.mode", "system");
  host.answer("showPicker", { kind: "selected", id: "One Light" });
  await host.run("themes.select");

  assert.deepEqual(await selection(), { mode: "system", dark: "Knot Islands Dark", light: "One Light" });
  assert.deepEqual(host.record(RECORD_KEY), { light: "One Light" });
});

test("dismissing the picker changes nothing", async () => {
  await start();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("themes.select");

  assert.deepEqual(await selection(), { mode: "dark", dark: "Knot Islands Dark", light: "Knot Islands Light" });
  assert.equal(host.record(RECORD_KEY), undefined);
});

test("an unreadable record keeps the defaults", async () => {
  host.setRecord(RECORD_KEY, { mode: "sepia", dark: 4 });
  await start();
  assert.deepEqual(await selection(), { mode: "dark", dark: "Knot Islands Dark", light: "Knot Islands Light" });
});

test("highlighting previews a theme and dismissing restores the settings", async () => {
  await start();
  const seen: unknown[] = [];
  const unobserve = await settings.observe("theme.light", async () => {
    seen.push(await settings.get("theme.light"));
  });
  host.highlight("Solarized Light", "Solarized Dark", null);
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("themes.select");
  await unobserve[Symbol.asyncDispose]();

  assert.ok(seen.includes("Solarized Light"));
  assert.deepEqual(await selection(), { mode: "dark", dark: "Knot Islands Dark", light: "Knot Islands Light" });
  assert.equal(host.record(RECORD_KEY), undefined);
});

test("selecting after previewing keeps the selected theme", async () => {
  await start();
  host.highlight("Solarized Dark", "One Light");
  host.answer("showPicker", { kind: "selected", id: "One Light" });
  await host.run("themes.select");

  assert.deepEqual(await selection(), { mode: "light", dark: "Knot Islands Dark", light: "One Light" });
  assert.deepEqual(host.record(RECORD_KEY), { light: "One Light", mode: "light" });
});
