import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { settings } from "knot";
import * as host from "knot/testing";
import { backendContract, vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { LIMIT, OUTPUT_VIEW, SHOW_OUTPUT, TOGGLE_OUTPUT, trimmed } from "../src/output.js";

beforeEach(() => {
  host.reset();
  started = null;
});

let started: Promise<unknown> | null = null;
const running = () => (started ??= start());

async function backend(id: string) {
  await running();
  const serving = await backendContract(id).serve({
    repositories: () => [],
    repositoryOf: () => null,
    baseline: () => null,
    status: () => ({ files: [], groups: [], ref: null }),
   
    discard: () => {}, stage: () => true, unstage: () => true,
    commitOptions: () => [],
    commitMessage: () => null,
    commit: () => null,
    blame: () => null, hunkActions: () => [],
  });
  await (await vcs.client()).register(id);
  return serving;
}

/** The text of the buffer the output's editor shows. */
async function shown(): Promise<string> {
  const layout = host.view("vcs.output").updates.at(-1)!.layout as unknown as { children: any[] };
  const editor = layout.children.find((member) => member.type === "editor");
  return (await editor.buffer.snapshot()).text;
}

const entry = (command: string, output = "", failed = false) => ({
  backend: "fake",
  repository: "file:///work",
  command,
  output,
  failed,
});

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
  assert.equal(await shown(), "");
});

test("each command appends a block with its line, output, and result", async () => {
  await backend("fake");
  const client = await vcs.client();
  await client.log(entry("git add -A -- a.txt"));
  await client.log(entry("git commit", "hook said no", true));
  assert.equal(
    await shown(),
    "[fake] file:///work\n$ git add -A -- a.txt\nDone\n\n" +
      "[fake] file:///work\n$ git commit\nhook said no\nFailed\n\n",
  );
});

test("a backend that is not registered cannot log", async () => {
  await backend("fake");
  const client = await vcs.client();
  await client.log({ ...entry("git status"), backend: "other" });
  assert.equal(await shown(), "");
  const served = await backend("later");
  await (await vcs.client()).unregister("later");
  await (await vcs.client()).log({ ...entry("git status"), backend: "later" });
  await served[Symbol.asyncDispose]();
  assert.equal(await shown(), "");
});

test("the log keeps its end, from the start of a line", async () => {
  const line = "x".repeat(99) + "\n";
  const long = line.repeat(Math.ceil((LIMIT * 2) / line.length));
  const cut = trimmed(long);
  assert.ok(cut.length <= LIMIT && cut.length > LIMIT - line.length);
  assert.ok(cut.startsWith(line));
  assert.equal(trimmed("short\n"), "short\n");

  await backend("fake");
  const client = await vcs.client();
  await client.log(entry("git big", long));
  await client.log(entry("git last"));
  const text = await shown();
  assert.ok(text.length <= LIMIT);
  assert.ok(text.endsWith("$ git last\nDone\n\n"));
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

test("a trace line is timestamped and shown only when vcs.debug is on", async () => {
  await backend("fake");
  const client = await vcs.client();
  await client.trace({ backend: "fake", repository: "file:///work", message: "hidden" });
  assert.equal(await shown(), "");
  await settings.set("vcs.debug", true);
  await client.trace({ backend: "fake", repository: "file:///work", message: "changed received" });
  assert.match(await shown(), /^\d\d:\d\d:\d\d\.\d{3} \[fake\] file:\/\/\/work changed received\n$/);
});
