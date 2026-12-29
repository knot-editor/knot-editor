import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { register } from "./backend.js";

const ROOT = "file:///work";

beforeEach(() => host.reset());

const settle = async () => {
  for (let turn = 0; turn < 10; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

test("a window without a repository shows the tree alone", async () => {
  host.openWindow({ roots: [] });
  await start();
  await settle();
  assert.deepEqual((host.view("vcs.changes").updates.at(-1)!.layout as unknown as { children: any[] }).children.map((member) => member.type), ["tree"]);
});

test("the message editor has a ruler at the width of a commit message and no gutter", async () => {
  await start();
  assert.deepEqual(host.writtenSetting("editor.rulers", { view: "vcs.changes" }), [72]);
  assert.equal(host.writtenSetting("editor.gutter", { view: "vcs.changes" }), false);
});

test("Cmd+Alt+C and Cmd+Enter are bound, and the focus command shows the tool window", async () => {
  host.openWindow({ roots: [ROOT] });
  await start();
  await register("one", { repositories: () => [ROOT] });
  await settle();
  const bound = host.bindings().map((binding) => [binding.key, binding.command]);
  assert.ok(bound.some(([key, command]) => /-alt-c$/.test(String(key)) && command === "vcs.focusCommitMessage"));
  assert.ok(bound.some(([key, command]) => /-enter$/.test(String(key)) && command === "vcs.commit.fromMessage"));
  assert.equal(host.view("vcs.changes").visible, true);
  assert.equal(await host.run("vcs.focusCommitMessage"), "completed");
  const [focused] = host.view("vcs.changes").focuses;
  assert.match(String(focused), /^message:/);
});
