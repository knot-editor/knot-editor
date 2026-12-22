import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, settings } from "knot";
import * as host from "knot/testing";
import { sectionContract, welcome as welcomeContract } from "../src/contract.js";
import { start, TREE_ID } from "../src/extension.js";

const ROOT = "file:///work/app";
let window: ReturnType<typeof host.openWindow>;
let asked: (readonly string[])[];
let limits: number[];

beforeEach(async () => {
  host.reset();
  asked = [];
  limits = [];
  window = host.openWindow({ roots: [ROOT] });
  await commands.register("file.new", () => {}, { title: "New Document" });
  await start();
});

async function provide(id: string, title: string, rows: () => { label: string; detail?: string | null; icon?: { file: string }; pills?: { text: string; color: string }[]; command: string }[]) {
  await sectionContract(id).serve({
    rows: ({ roots, limit }) => {
      asked.push(roots);
      limits.push(limit);
      return rows();
    },
  });
  await (await welcomeContract.client()).register({ id, title });
}

async function sections() {
  const roots = (await host.treeItems(TREE_ID, window)).filter((root) => root.kind === "group" && root.id !== "project");
  return Promise.all(
    roots.map(async (root) => [root.label, (await host.treeItems(TREE_ID, window, root.id)).map((item) => item.label)] as const),
  );
}

test("a provider's section follows the commands, with the window's roots asked for its rows", async () => {
  await provide("recent", "Recent Files", () => [{ label: "a.ts", detail: "src", command: "open" }]);
  assert.deepEqual(await sections(), [["Commands", ["New Document"]], ["Recent Files", ["a.ts"]]]);
  assert.ok(asked.every((roots) => roots.length === 1 && roots[0] === ROOT));
  const [row] = await host.treeItems(TREE_ID, window, (await host.treeItems(TREE_ID, window))[2]!.id);
  assert.equal(row!.description, "src");
});

test("a row's icon reaches the tree item", async () => {
  await provide("recent", "Recent Files", () => [{ label: "a.ts", icon: { file: "a.ts" }, command: "open" }]);
  const [row] = await host.treeItems(TREE_ID, window, (await host.treeItems(TREE_ID, window))[2]!.id);
  assert.deepEqual(row!.icon, { file: "a.ts" });
});

test("a row's pills reach the tree item", async () => {
  await provide("recent", "Recent Projects", () => [{ label: "Knot", pills: [{ text: "KN", color: "#123456" }], command: "open" }]);
  const [row] = await host.treeItems(TREE_ID, window, (await host.treeItems(TREE_ID, window))[2]!.id);
  assert.deepEqual(row!.pills, [{ text: "KN", color: "#123456" }]);
});

test("welcome.sections orders providers' sections and an empty one is left out", async () => {
  await provide("recent", "Recent Files", () => [{ label: "a.ts", command: "open" }]);
  await provide("none", "Nothing", () => []);
  await settings.set("welcome.sections", ["recent"]);
  assert.deepEqual((await sections()).map(([title]) => title), ["Recent Files", "Commands"]);
});

test("a section whose call fails is dropped, and a change invalidates the tree", async () => {
  let fail = false;
  await provide("recent", "Recent Files", () => {
    if (fail) throw new Error("boom");
    return [{ label: "a.ts", command: "open" }];
  });
  const before = host.view(TREE_ID).invalidations;
  await (await welcomeContract.client()).changed("recent");
  assert.ok(host.view(TREE_ID).invalidations > before);
  fail = true;
  assert.deepEqual((await sections()).map(([title]) => title), ["Commands"]);
});

test("a window's tabs changing invalidates the tree", async () => {
  const before = host.view(TREE_ID).invalidations;
  await host.emit({ type: "presentationsChanged", window: { target: window } as never });
  assert.ok(host.view(TREE_ID).invalidations > before);
});

test("providers are asked for as many rows as welcome.rows allows", async () => {
  await provide("recent", "Recent Files", () => []);
  await sections();
  assert.equal(limits.at(-1), 5);
  await settings.set("welcome.rows", 2);
  await sections();
  assert.equal(limits.at(-1), 2);
});
