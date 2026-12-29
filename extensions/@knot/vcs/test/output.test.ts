import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { OUTPUT_VIEW, SHOW_OUTPUT, TOGGLE_OUTPUT } from "../src/output.js";

beforeEach(() => {
  host.reset();
  started = null;
});

let started: Promise<unknown> | null = null;
const running = () => (started ??= start());

test("the output is a hidden tool window of a following editor on a read-only buffer", async () => {
  await running();
  const { contribution, visible, updates } = host.view("vcs.output");
  assert.equal(contribution.content?.kind, "layout");
  assert.equal(contribution.placement?.location, "bottomRight");
  assert.equal(visible, false);
  const layout = updates.at(-1)!.layout as unknown as { children: any[] };
  assert.equal(layout.children.length, 1);
  assert.equal(layout.children[0].type, "editor");
  assert.equal(layout.children[0].follow, true);
  assert.equal(host.writtenSetting("editor.gutter", { view: "vcs.output" }), false);
  assert.equal(host.writtenSetting("editor.renderWhitespace", { view: "vcs.output" }), "none");
});

test("Show Version Control Output shows and focuses the tool window", async () => {
  await running();
  host.openWindow();
  assert.equal(host.view("vcs.output").visible, false);
  await host.run(SHOW_OUTPUT);
  assert.equal(host.view("vcs.output").visible, true);
});

test("Toggle Version Control Output shows the tool window, then hides it", async () => {
  await running();
  host.openWindow();
  await host.run(TOGGLE_OUTPUT);
  assert.equal(host.view("vcs.output").visible, true);
  await host.run(TOGGLE_OUTPUT);
  assert.equal(host.view("vcs.output").visible, false);
});

test("the Changes toolbar has an output button", async () => {
  host.openWindow();
  await running();
  for (let turn = 0; turn < 8; turn += 1) await new Promise((resolve) => setImmediate(resolve));
  const toolbar = host.view("vcs.changes").updates.at(-1)?.toolbar ?? [];
  const output = toolbar.find((button) => "command" in button && button.command === TOGGLE_OUTPUT);
  assert.deepEqual(output && "toggled" in output ? output.toggled : null, { view: OUTPUT_VIEW });
});
