import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { defaultColor } from "../src/registry.js";
import { OPEN_COMMAND } from "../src/toolbar.js";
import { ALPHA, BETA, seedProject, seedSession, startLaunched } from "./support.js";

beforeEach(() => host.reset());

const widget = (window: ReturnType<typeof host.openWindow>) =>
  host.toolbarItems(window).map((item) => [item.text, item.command?.name]);

test("each window's widget shows its project's name and follows renames and opened projects", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("b", "Beta", [BETA]);
  seedSession("a", "active");
  seedSession("b", "suspended");
  const bound = host.openWindow({ roots: [ALPHA] });
  const unbound = host.openWindow();
  await startLaunched();

  assert.deepEqual(widget(bound), [["Alpha", OPEN_COMMAND]]);
  assert.deepEqual(widget(unbound), []);

  host.answer("showInput", { kind: "accepted", value: "Renamed", highlighted: null });
  await host.run("projects.rename-current", { window: bound });
  assert.deepEqual(widget(bound), [["Renamed", OPEN_COMMAND]]);

  host.answer("showPicker", { kind: "action", id: "b", action: "new-window", query: "" });
  await host.run(OPEN_COMMAND, { window: bound });
  // The window stays as it is and the project opens in a window of its own.
  const shown = host.windowTargets().flatMap((window) => host.toolbarItems(window).map((item) => item.text));
  assert.deepEqual(shown.filter((text) => text !== "").sort(), ["Beta", "Renamed"]);
});

test("a window's badge, title, and accent name its project and its color", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("b", "Beta", [BETA]);
  seedSession("a", "active");
  seedSession("b", "suspended");
  const bound = host.openWindow({ roots: [ALPHA] });
  const unbound = host.openWindow();
  await startLaunched();

  const color = `project.color${defaultColor("a")}`;
  assert.deepEqual(host.toolbarItems(bound)[0]?.badge, { text: "AL", color });
  assert.equal(host.windowTitle(bound), "Alpha");
  assert.equal(host.windowAccent(bound), color);
  assert.equal(host.windowTitle(unbound), null);
  assert.equal(host.windowAccent(unbound), null);

  // Choosing a color previews each highlighted one and settles on the pick.
  host.highlight("2", "5");
  host.answer("showPicker", { kind: "selected", id: "7" });
  await host.run("projects.color-current", { window: bound });
  assert.equal(host.windowAccent(bound), "project.color7");
  assert.deepEqual(host.toolbarItems(bound)[0]?.badge, { text: "AL", color: "project.color7" });

  // Dismissing restores the earlier color.
  host.highlight("1");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("projects.color-current", { window: bound });
  assert.equal(host.windowAccent(bound), "project.color7");
});
