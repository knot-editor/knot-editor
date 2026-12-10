import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, settings } from "knot";
import * as host from "knot/testing";
import { start, TREE_ID, VIEW_ID } from "../src/extension.js";

const ran: unknown[] = [];

beforeEach(async () => {
  host.reset();
  ran.length = 0;
  await commands.register("file.new", (context) => void ran.push(context.arguments), { title: "New Document" });
  await commands.register("file.open", () => {}, { title: "Open…" });
  await commands.register("workspace.search-everywhere", () => {}, { title: "Search Everywhere" });
  host.bindKey("file.new", "cmd-n", false);
});

async function rows() {
  const window = host.openWindow();
  const roots = await host.treeItems(TREE_ID, window);
  const children = await host.treeItems(TREE_ID, window, roots[0]!.id);
  return { roots, children };
}

test("the empty center embeds a tree of the commands that exist, with their keys", async () => {
  await start();
  const { roots, children } = await rows();
  assert.deepEqual(roots.map((item) => item.label), ["Commands"]);
  assert.deepEqual(roots.map((item) => item.selectable), [false]);
  assert.deepEqual(
    children.map((item) => [item.label, item.keys]),
    [["Search Everywhere", null], ["New Document", "cmd-n"], ["Open…", null]],
  );
  const layout = host.view(VIEW_ID).updates[0]!.layout as unknown as {
    maxWidth: number;
    navigation: string;
    dividers: boolean;
    children: { type: string; size?: string }[];
  };
  assert.deepEqual(layout.children.map((member) => member.type), ["spacer", "controls", "controls", "tree"]);
  assert.deepEqual([layout.maxWidth, layout.navigation, layout.dividers, layout.children[3]!.size], [640, "continuous", false, "fit"]);
});

test("a row's command runs the command it stands for, without the tree's gesture", async () => {
  await start();
  const { children } = await rows();
  const row = children.find((item) => item.label === "New Document")!;
  await commands.invoke(row.command!, { gesture: "enter", arguments: row.arguments ?? null });
  assert.deepEqual(ran, [null]);
});

test("changing the settings invalidates the tree", async () => {
  await start();
  const before = host.view(TREE_ID).invalidations;
  await settings.set("welcome.commands", ["file.open"]);
  assert.ok(host.view(TREE_ID).invalidations > before);
  const { children } = await rows();
  assert.deepEqual(children.map((item) => item.label), ["Open…"]);
});

test("a window with a project shows it first in the tree", async () => {
  await start();
  const window = host.openWindow({ roots: ["file:///work/app/"] });
  const roots = await host.treeItems(TREE_ID, window);
  assert.deepEqual(roots.map((item) => item.label), ["Current Project", "Commands"]);
  const [project] = await host.treeItems(TREE_ID, window, roots[0]!.id);
  assert.deepEqual([project!.label, project!.description], ["app", "/work/app"]);
});
