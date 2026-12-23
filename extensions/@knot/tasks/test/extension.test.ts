import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands } from "knot";
import * as host from "knot/testing";
import { tasks } from "../src/contract.js";
import { bindKeys, RERUN, RUN, start } from "../src/extension.js";

beforeEach(() => host.reset());

const setup = async () => {
  const document = host.addDocument({ uri: "file:///work/app/src/a.rs", text: "a\nb\nc\n" });
  const window = host.openWindow({ roots: ["file:///work/app"], documents: [document] });
  await start();
  return { window, client: await tasks.client() };
};

test("Run Task lists the defined tasks and runs the chosen one in a keyed terminal", async () => {
  const { client } = await setup();
  await client.define({ label: "Build", command: (c) => `make ${c.line}` });
  await client.define({ label: "Test", command: { program: "cargo", args: ["test"] } });
  host.answer("showPicker", { kind: "selected", id: "0" });
  await host.run(RUN);
  const picker = host.prompts().at(-1)!.options as { title: string; items: unknown[] };
  assert.equal(picker.title, "Run Task");
  assert.deepEqual(picker.items, [{ id: "0", label: "Build" }, { id: "1", label: "Test" }]);
  const [open] = host.terminalOpens();
  assert.deepEqual(open, {
    command: "/bin/sh",
    args: ["-c", "make 0"],
    cwd: "file:///work/app",
    name: "Build",
    key: "task:0",
    location: "builtin.tasks",
  });
});

test("a task located in the editor runs in the center", async () => {
  const { client } = await setup();
  await client.define({ label: "Build", command: "make", location: "editor" });
  host.answer("showPicker", { kind: "selected", id: "0" });
  await host.run(RUN);
  assert.equal(host.terminalOpens()[0]!.location, "editor");
});

test("Tasks is a hidden container whose new tab is Run Task", async () => {
  await setup();
  const { contribution, visible } = host.view("builtin.tasks");
  assert.equal(contribution.newTab, RUN);
  assert.equal(contribution.content, undefined);
  assert.equal(contribution.placement?.location, "bottomRight");
  assert.equal(visible, false);
});

test("Run Task shows its picker in place of its palette row", async () => {
  await setup();
  const listed = await commands.list();
  assert.equal(listed.find((command) => command.name === RUN)?.opens, true);
  assert.equal(listed.find((command) => command.name === RERUN)?.opens, false);
});

test("running a task again uses the same terminal key", async () => {
  const { client } = await setup();
  await client.define({ label: "Build", command: "make" });
  host.answer("showPicker", { kind: "selected", id: "0" });
  await host.run(RUN);
  host.answer("showPicker", { kind: "selected", id: "0" });
  await host.run(RUN);
  assert.equal(host.terminalOpens().length, 2);
  assert.equal(host.terminalOpens()[0]!.key, host.terminalOpens()[1]!.key);
});

test("Rerun Last Task runs the last task, and is unavailable before any", async () => {
  const { client } = await setup();
  await client.define({ label: "Build", command: "make" });
  assert.equal(await host.run(RERUN), "unavailable");
  host.answer("showPicker", { kind: "selected", id: "0" });
  await host.run(RUN);
  assert.equal(await host.run(RERUN), "completed");
  assert.equal(host.terminalOpens().length, 2);
});

test("disposing a definition removes the task", async () => {
  const { client } = await setup();
  const handle = await client.define({ label: "Build", command: "make" });
  await client.define({ label: "Lint", command: "lint" });
  await handle[Symbol.asyncDispose]();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(RUN);
  assert.deepEqual((host.prompts().at(-1)!.options as { items: unknown[] }).items, [{ id: "1", label: "Lint" }]);
  assert.equal(host.terminalOpens().length, 0);
});

test("Rerun Last Task is unavailable once the last task is removed", async () => {
  const { client } = await setup();
  const handle = await client.define({ label: "Build", command: "make" });
  host.answer("showPicker", { kind: "selected", id: "0" });
  await host.run(RUN);
  await handle[Symbol.asyncDispose]();
  assert.equal(await host.run(RERUN), "unavailable");
  assert.equal(host.terminalOpens().length, 1);
});

test("a task restricted to another folder is not listed", async () => {
  const { client } = await setup();
  await client.define({ label: "Here", command: "a", folder: "file:///work/app" });
  await client.define({ label: "There", command: "b", folder: "file:///work/other" });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(RUN);
  assert.deepEqual((host.prompts().at(-1)!.options as { items: { label: string }[] }).items.map((i) => i.label), ["Here"]);
});

const lines = (items: unknown) => (items as { id: string }[]).map((item) => item.id);

test("Run Task runs a typed line at the root, and lists it next time, most recent first", async () => {
  await setup();
  host.answer("showPicker", { kind: "query", query: " make ", toggled: [], highlighted: null, path: [] });
  await host.run(RUN);
  host.answer("showPicker", { kind: "query", query: "ls", toggled: [], highlighted: null, path: [] });
  await host.run(RUN);
  host.answer("showPicker", { kind: "query", query: "make", toggled: [], highlighted: null, path: [] });
  await host.run(RUN);
  assert.deepEqual(host.terminalOpens()[0], {
    command: "/bin/sh",
    args: ["-c", "make"],
    cwd: "file:///work/app",
    name: "make",
    key: "adhoc:file:///work/app:make",
    location: "builtin.tasks",
  });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(RUN);
  const picker = host.prompts().at(-1)!.options as { acceptsQuery: boolean; items: unknown[] };
  assert.equal(picker.acceptsQuery, true);
  assert.deepEqual(lines(picker.items), ["adhoc:make", "adhoc:ls"]);
});

test("choosing a recent line runs it, and Rerun Last Task repeats it", async () => {
  await setup();
  host.answer("showPicker", { kind: "query", query: "ls", toggled: [], highlighted: null, path: [] });
  await host.run(RUN);
  host.answer("showPicker", { kind: "selected", id: "adhoc:ls", path: [] });
  await host.run(RUN);
  assert.equal(await host.run(RERUN), "completed");
  assert.deepEqual(host.terminalOpens().map((open) => open.args), [["-c", "ls"], ["-c", "ls"], ["-c", "ls"]]);
});

test("recent lines are kept per workspace root", async () => {
  const document = host.addDocument({ uri: "file:///work/app/a.rs", text: "a" });
  host.openWindow({ roots: ["file:///work/app"], documents: [document] });
  await start();
  host.answer("showPicker", { kind: "query", query: "ls", toggled: [], highlighted: null, path: [] });
  await host.run(RUN);
  const other = host.addDocument({ uri: "file:///work/other/b.rs", text: "b" });
  const window = host.openWindow({ roots: ["file:///work/other"], documents: [other] });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(RUN, { window });
  assert.deepEqual(lines((host.prompts().at(-1)!.options as { items: unknown[] }).items), []);
});

test("Run Task and Rerun Last Task have keys, and macOS terminals keep ctrl-r", () => {
  const bound = (os: Parameters<typeof bindKeys>[0]) => {
    host.reset();
    bindKeys(os);
    return host.bindings().map((binding) => [binding.key, binding.command, binding.view ?? null]);
  };
  assert.deepEqual(bound("macos"), [
    ["ctrl-alt-r", RUN, null],
    ["ctrl-r", RERUN, null],
    ["ctrl-r", null, "terminal"],
  ]);
  for (const os of ["windows", "linux"] as const) {
    assert.deepEqual(bound(os), [["ctrl-alt-r", RUN, null], ["ctrl-f5", RERUN, null]]);
  }
});
