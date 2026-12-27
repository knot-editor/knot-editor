import assert from "node:assert/strict";
import { test } from "node:test";
import { adhocId, adhocItems, adhocLaunch, adhocLine, historyName, appliesTo, isUnder, launchOf, rootFor, visible, type Context, type Entry } from "../src/model.js";

const context = (over: Partial<Context> = {}): Context => ({
  uri: "file:///work/app/src/a.rs",
  line: 3,
  root: "file:///work/app",
  window: "w1",
  ...over,
});
const entry = (id: string, task: Entry["task"]): Entry => ({ id, task });

test("a shell line runs under sh with the root as its directory", async () => {
  const launch = await launchOf(entry("1", { label: "Build", command: "make -j4" }), context(), "linux");
  assert.deepEqual(launch, {
    command: "/bin/sh",
    args: ["-c", "make -j4"],
    cwd: "file:///work/app",
    name: "Build",
    key: "task:1",
    location: "builtin.tasks",
  });
});

test("shell lines run verbatim under cmd.exe on Windows", async () => {
  for (const line of [
    "make -j4",
    'git commit -m "a b"',
    '"C:\\Program Files\\app.exe" "a b"',
  ]) {
    const task = await launchOf(entry("1", { label: "Build", command: line }), context(), "windows");
    const adhoc = adhocLaunch(line, null, "windows");
    for (const { command, args, windowsVerbatimArguments } of [task, adhoc]) {
      assert.equal(command, "cmd.exe");
      assert.deepEqual(args, ["/d", "/s", "/c", `"${line}"`]);
      assert.equal(windowsVerbatimArguments, true);
    }
  }
});

test("a program keeps its arguments, and cwd and env win over the defaults", async () => {
  const launch = await launchOf(
    entry("2", {
      label: "Test",
      command: { program: "cargo", args: ["test"] },
      cwd: "file:///elsewhere",
      env: { RUST_LOG: "debug", NO: null },
    }),
    context(),
    "linux",
  );
  assert.equal(launch.command, "cargo");
  assert.deepEqual(launch.args, ["test"]);
  assert.equal(launch.cwd, "file:///elsewhere");
  assert.deepEqual(launch.env, { RUST_LOG: "debug", NO: null });
});

test("functions of the context give the command, cwd and env", async () => {
  const launch = await launchOf(
    entry("3", {
      label: "Run line",
      command: (c) => `run ${c.uri} ${c.line}`,
      cwd: async (c) => `${c.root}/src`,
      env: (c) => ({ WINDOW: c.window }),
    }),
    context(),
    "linux",
  );
  assert.deepEqual(launch.args, ["-c", "run file:///work/app/src/a.rs 3"]);
  assert.equal(launch.cwd, "file:///work/app/src");
  assert.deepEqual(launch.env, { WINDOW: "w1" });
});

test("without a root the directory is left to the terminal", async () => {
  const launch = await launchOf(entry("4", { label: "x", command: "ls" }), context({ root: null }), "linux");
  assert.equal("cwd" in launch, false);
});

test("a folder restricts a task to contexts under it", () => {
  const task = { label: "x", command: "ls", folder: "file:///work/app/" };
  assert.equal(appliesTo(task, context()), true);
  assert.equal(appliesTo(task, context({ uri: null, root: "file:///work/app" })), true);
  assert.equal(appliesTo(task, context({ uri: "file:///work/app2/a.rs", root: "file:///work/app2" })), false);
  assert.equal(appliesTo(task, context({ uri: null, root: null })), false);
  assert.equal(appliesTo({ label: "y", command: "ls" }, context({ uri: null, root: null })), true);
});

test("visible keeps definition order and drops other folders' tasks", () => {
  const entries = [
    entry("1", { label: "a", command: "a" }),
    entry("2", { label: "b", command: "b", folder: "file:///other" }),
    entry("3", { label: "c", command: "c", folder: "file:///work" }),
  ];
  assert.deepEqual(visible(entries, context()).map((e) => e.id), ["1", "3"]);
});

test("the root of a document is the deepest holding it, else the first", () => {
  const roots = ["file:///work", "file:///work/app", "file:///lib"];
  assert.equal(rootFor("file:///work/app/a.rs", roots), "file:///work/app");
  assert.equal(rootFor("file:///elsewhere/a.rs", roots), "file:///work");
  assert.equal(rootFor(null, roots), "file:///work");
  assert.equal(rootFor("file:///a", []), null);
  assert.equal(isUnder("file:///work/app", "file:///work/app/"), true);
});

test("ad-hoc lines run under sh at the root, in a terminal named by root and line", () => {
  assert.deepEqual(adhocLaunch("ls -l", "file:///a", "linux"), {
    command: "/bin/sh",
    args: ["-c", "ls -l"],
    name: "ls -l",
    key: "adhoc:file:///a:ls -l",
    location: "builtin.tasks",
    cwd: "file:///a",
  });
  assert.equal("cwd" in adhocLaunch("ls", null, "linux"), false);
});

test("history is named per root, and picker ids tell lines from tasks", () => {
  assert.notEqual(historyName("file:///a"), historyName("file:///b"));
  assert.equal(adhocLine(adhocId("make: all")), "make: all");
  assert.equal(adhocLine("3"), null);
  assert.deepEqual(adhocItems(["b", "a"]).map((item) => item.label), ["b", "a"]);
});
