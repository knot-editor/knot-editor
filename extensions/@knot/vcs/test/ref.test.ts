import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { windows } from "knot";
import * as host from "knot/testing";
import { vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { register } from "./backend.js";

type Ref = { label: string; tooltip?: string; command?: { name: string; arguments?: { repository: string } } } | null;

let started: Promise<unknown> | null = null;
const running = () => (started ??= start());

beforeEach(() => {
  host.reset();
  started = null;
});

const settle = async () => {
  for (let turn = 0; turn < 8; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

const A = "file:///a";
const B = "file:///b";

/** A backend whose repositories are the given roots and whose ref is read from `refs` by repository. */
async function backend(refs: Record<string, Ref>) {
  await running();
  return register("one", {
    repositories: (root) => Object.keys(refs).filter((repository) => root === repository || repository.startsWith(`${root}/`)),
    repositoryOf: (directory) => Object.keys(refs).find((repository) => directory === repository || directory.startsWith(`${repository}/`)) ?? null,
    status: (repository) => ({ files: [], groups: [], ref: refs[repository] ?? null }),
  });
}

/** What the window's status bar shows for the ref item. */
function shown(window: ReturnType<typeof host.openWindow>) {
  const item = host.statusItems(window).find((candidate) => candidate.id === "vcs.ref");
  return item === undefined ? null : { text: item.text, icon: item.icon, tooltip: item.tooltip, command: item.command };
}

test("a window shows the ref of its first root", async () => {
  const window = host.openWindow({ roots: [A] });
  await backend({ [A]: { label: "main", tooltip: "Branch main" } });
  await settle();
  assert.deepEqual(shown(window), { text: "main", icon: "vcs.branch", tooltip: "Branch main\n/a", command: undefined });
});

test("the ref's command is what a click on the item runs", async () => {
  const window = host.openWindow({ roots: [A] });
  const command = { name: "one.menu", arguments: { repository: A } };
  await backend({ [A]: { label: "main", command } });
  await settle();
  assert.deepEqual(shown(window)?.command, command);
});

test("the focused editor's repository wins over the first root's", async () => {
  await running();
  const document = host.addDocument({ uri: `${B}/src/file.txt` });
  const window = host.openWindow({ roots: [A, B], documents: [document] });
  await backend({ [A]: { label: "first" }, [B]: { label: "second" } });
  await settle();
  assert.equal(shown(window)?.text, "b › second");
});

test("a focused file outside every repository falls back to the first root", async () => {
  await running();
  const document = host.addDocument({ uri: "file:///elsewhere/file.txt" });
  const window = host.openWindow({ roots: [A], documents: [document] });
  await backend({ [A]: { label: "main" } });
  await settle();
  assert.equal(shown(window)?.text, "main");
});

test("a window without a repository shows nothing", async () => {
  const window = host.openWindow({ roots: ["file:///plain"] });
  const bare = host.openWindow({});
  await backend({ [A]: { label: "main" } });
  await settle();
  assert.equal(shown(window), null);
  assert.equal(shown(bare), null);
});

test("a repository the backend has no ref for shows nothing", async () => {
  const window = host.openWindow({ roots: [A] });
  await backend({ [A]: null });
  await settle();
  assert.equal(shown(window), null);
});

test("each window shows its own ref", async () => {
  const first = host.openWindow({ roots: [A] });
  const second = host.openWindow({ roots: [B] });
  await backend({ [A]: { label: "one" }, [B]: { label: "two" } });
  await settle();
  assert.equal(shown(first)?.text, "one");
  assert.equal(shown(second)?.text, "two");
});

test("the ref follows the focused editor", async () => {
  await running();
  const inA = host.addDocument({ uri: `${A}/x.txt` });
  const inB = host.addDocument({ uri: `${B}/y.txt` });
  const window = host.openWindow({ roots: [A, B], documents: [inA] });
  await backend({ [A]: { label: "one" }, [B]: { label: "two" } });
  await settle();
  assert.equal(shown(window)?.text, "a › one");

  host.present(window, inB);
  await host.emit({ type: "activeTargetChanged", activeWindow: window, activeTarget: host.tabTarget(window, 1) });
  await settle();
  assert.equal(shown(window)?.text, "b › two");
});

test("the ref follows the roots of the window", async () => {
  const window = host.openWindow({ roots: [A] });
  await backend({ [A]: { label: "one" }, [B]: { label: "two" } });
  await settle();

  const workspace = host.setRoots(window, [B]);
  await host.emit({ type: "workspaceChanged", workspace });
  await settle();
  assert.equal(shown(window)?.text, "two");

  host.setRoots(window, ["file:///plain"]);
  await host.emit({ type: "workspaceChanged", workspace: (await windows.get(window))!.workspace });
  await settle();
  assert.equal(shown(window), null);
});

test("a change reported by the backend updates the ref", async () => {
  const window = host.openWindow({ roots: [A] });
  const refs: Record<string, Ref> = { [A]: { label: "main" } };
  await backend(refs);
  await settle();
  assert.equal(shown(window)?.text, "main");

  refs[A] = { label: "abc1234" };
  await (await vcs.client()).changed({ backend: "one", repository: A });
  await settle();
  assert.equal(shown(window)?.text, "abc1234");
});

test("a status change updates the ref", async () => {
  const window = host.openWindow({ roots: [A] });
  const refs: Record<string, Ref> = { [A]: { label: "main" } };
  await backend(refs);
  await settle();

  refs[A] = { label: "other" };
  await (await vcs.client()).statusChanged({ backend: "one", repository: A });
  await settle();
  assert.equal(shown(window)?.text, "other");
});

test("a busy repository shows its label and a busy icon until it is cleared", async () => {
  const window = host.openWindow({ roots: [A] });
  await backend({ [A]: { label: "main", tooltip: "Branch main" } });
  await settle();
  const client = await vcs.client();

  await client.busy({ backend: "one", repository: A, label: "Pushing…" });
  await settle();
  assert.deepEqual(shown(window), { text: "main", icon: "vcs.busy", tooltip: "Pushing…\n/a", command: undefined });

  await client.busy({ backend: "one", repository: A, label: null });
  await settle();
  assert.deepEqual(shown(window), { text: "main", icon: "vcs.branch", tooltip: "Branch main\n/a", command: undefined });
});

test("a withdrawn backend takes its ref and its running operation with it", async () => {
  const window = host.openWindow({ roots: [A] });
  const refs = { [A]: { label: "main" } };
  const first = await backend(refs);
  await settle();
  await (await vcs.client()).busy({ backend: "one", repository: A, label: "Pushing…" });
  await first[Symbol.asyncDispose]();
  await settle();
  assert.equal(shown(window), null);
  await backend(refs);
  await settle();
  assert.equal(shown(window)?.icon, "vcs.branch");
});

test("a busy repository leaves other repositories' items alone", async () => {
  const first = host.openWindow({ roots: [A] });
  const second = host.openWindow({ roots: [B] });
  await backend({ [A]: { label: "one" }, [B]: { label: "two" } });
  await settle();
  await (await vcs.client()).busy({ backend: "one", repository: A, label: "Fetching…" });
  await settle();
  assert.equal(shown(first)?.icon, "vcs.busy");
  assert.equal(shown(second)?.icon, "vcs.branch");
});
