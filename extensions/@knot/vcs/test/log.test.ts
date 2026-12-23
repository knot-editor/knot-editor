import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { diffs } from "@knot/diff";
import type { Disposable, WindowTarget } from "knot";
import * as host from "knot/testing";
import { type Backend, vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { PAGE } from "../src/log.js";
import { register } from "./backend.js";

const ROOT = "file:///work";
const OTHER = "file:///other";

type Query = Parameters<Backend["log"]>[0];
type Refs = Awaited<ReturnType<Backend["refs"]>>;

/** A repository whose commits `c<n>` to `c1` are a line, with the branches given by name. */
type Fake = { count: number; branches: Record<string, string>; head: string; calls: string[]; queries: Query[] };

let started: Promise<unknown> | null = null;
const settle = async () => {
  for (let turn = 0; turn < 10; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

beforeEach(async () => {
  host.reset();
  started = null;
  await diffs.serve({ open: () => "diff", setActions: () => {}, setText: () => {}, keep: () => {}, activate: () => {}, close: () => {} });
});

const fake = (count = 3): Fake => ({ count, branches: { main: `c${count}`, topic: "c2" }, head: "main", calls: [], queries: [] });

async function backend(states: Record<string, Fake>): Promise<Disposable> {
  await (started ??= start());
  const registered = await register("one", {
    repositories: (root) => (root in states ? [root] : []),
    refs: (repository): Refs => {
      const state = states[repository]!;
      state.calls.push("refs");
      const refs = Object.entries(state.branches).map(([name, commit]) => ({ id: `refs/heads/${name}`, name, kind: "branch" as const, commit }));
      return { head: { commit: state.branches[state.head]!, ref: `refs/heads/${state.head}` }, refs };
    },
    log: (query) => {
      const state = states[query.repository]!;
      state.calls.push("log");
      state.queries.push(query);
      const tip = query.ref === undefined ? state.count : Number(state.branches[query.ref.slice("refs/heads/".length)]!.slice(1));
      const from = query.cursor === undefined ? tip : Number(query.cursor);
      const to = Math.max(0, from - query.count);
      const commits = [];
      for (let at = from; at > to; at -= 1) {
        commits.push({ id: `c${at}`, parents: at === 1 ? [] : [`c${at - 1}`], author: "Ada", email: "ada@example.com", date: Date.now(), summary: `Commit ${at}` });
      }
      return { commits, cursor: to === 0 ? null : String(to) };
    },
  });
  await settle();
  return registered;
}

const show = async (window: WindowTarget, shown = true) => {
  await host.setViewShown("vcs.log", window, shown);
  await settle();
};
const changed = async (repository = ROOT) => {
  await (await vcs.client()).changed({ backend: "one", repository });
  await settle();
};
const layout = () => host.view("vcs.log").updates.at(-1)!.layout as unknown as { children: any[] };
const controls = () => layout().children[0].items as any[];
const shownText = () => controls()[0].text.map((piece: { text: string }) => piece.text).join("");
const dropdown = (label: string) => controls().find((item) => item.label === label);
const choose = async (label: string, option: string) => {
  const { command, options } = dropdown(label);
  const { id } = options.find((each: { label: string }) => each.label === option);
  assert.equal(await host.run(command, { view: "vcs.log", arguments: { choice: id } }), "completed");
  await settle();
};
const invalidations = () => host.view("vcs.log.tree").invalidations;
const page = (window: WindowTarget, options?: { after?: string | null; count?: number }) => host.treePage("vcs.log.tree", window, null, options);
const labels = (items: readonly { label: unknown }[]) => items.map((item) => item.label);

test("the log starts hidden, and asks the backend nothing until it is shown", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await changed();
  assert.equal(host.view("vcs.log").visible, false);
  assert.deepEqual(host.view("vcs.log").updates, []);
  assert.deepEqual(state.calls, []);
  await show(window);
  assert.deepEqual(state.calls, ["refs"]);
  assert.deepEqual(labels((await page(window)).items), ["Commit 3", "Commit 2", "Commit 1"]);
});

test("a hidden log is refreshed once when shown again, and only if a change was reported", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await show(window);
  await page(window);
  await show(window, false);
  state.calls.length = 0;
  await show(window);
  assert.deepEqual(state.calls, []);

  await show(window, false);
  state.count = 4;
  state.branches.main = "c4";
  await changed();
  await changed();
  assert.deepEqual(state.calls, []);
  const before = invalidations();
  await show(window);
  assert.deepEqual(state.calls, ["refs"]);
  assert.equal(invalidations(), before + 1);
});

test("a commit's row has its graph, refs, author, date, and a menu to copy its hash", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  Object.assign(state.branches, { a: "c1", b: "c1", c: "c1", d: "c1" });
  await backend({ [ROOT]: state });
  await show(window);
  const [first, second, third] = (await page(window)).items;
  assert.deepEqual(first!.pills, [{ text: "main", color: "success" }]);
  assert.deepEqual(second!.pills, [{ text: "topic", color: "text.accent" }]);
  assert.deepEqual(third!.pills!.map((pill) => pill.text), ["a", "b", "c", "+1"]);
  assert.match(third!.tooltip!, /a, b, c, d$/);
  assert.deepEqual(first!.cells, ["Ada", "just now"]);
  assert.deepEqual(first!.graph!.below, [{ from: 0, to: 0, color: "graph.color0" }]);
  const [action] = first!.actions!;
  assert.deepEqual([action!.label, action!.menuOnly], ["Copy Commit Hash", true]);
  await host.run(action!.command, { view: "vcs.log.tree", arguments: action!.arguments! });
  assert.equal(host.clipboard(), "c3");
});

test("scrolling loads a page at a time, and a refresh loads as many rows as before", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake(PAGE * 2 + 1);
  await backend({ [ROOT]: state });
  await show(window);
  const first = await page(window);
  assert.deepEqual([first.items.length, first.more], [PAGE, true]);
  const second = await page(window, { after: first.items.at(-1)!.id });
  assert.deepEqual([second.items.length, second.more, second.items[0]!.label], [PAGE, true, `Commit ${PAGE + 1}`]);

  state.count += 1;
  state.branches.main = `c${state.count}`;
  await changed();
  const refreshed = await page(window, { count: PAGE * 2 });
  assert.deepEqual([refreshed.items.length, refreshed.items[0]!.label], [PAGE * 2, `Commit ${PAGE * 2 + 2}`]);
  assert.equal(refreshed.items[1]!.id, first.items[0]!.id);
  const rest = await page(window, { after: refreshed.items.at(-1)!.id });
  assert.deepEqual([rest.items.length, rest.more], [2, false]);
});

test("a change that leaves the refs as they were does not load the log again", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await show(window);
  const before = invalidations();
  await changed();
  assert.equal(invalidations(), before);
  state.branches.topic = "c1";
  await changed();
  assert.equal(invalidations(), before + 1);
});

test("the branch dropdown lists all branches first, then the current one, and loads one page of the chosen", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  state.head = "topic";
  await backend({ [ROOT]: state });
  await show(window);
  await page(window);
  assert.equal(shownText(), "Commits in work on all branches");
  assert.equal(dropdown("Choose Repository"), undefined);
  const [, name, , branch] = controls()[0].text;
  assert.deepEqual([name.fontWeight, name.command], [700, undefined]);
  assert.deepEqual([branch.fontWeight, branch.command, branch.options], [700, "vcs.log.chooseBranch", dropdown("Choose Branch").options]);
  assert.deepEqual(
    dropdown("Choose Branch").options.map((option: any) => [option.label, option.description]),
    [["All branches", undefined], ["topic", "current"], ["main", undefined]],
  );
  await choose("Choose Branch", "topic");
  assert.equal(shownText(), "Commits in work on topic");
  assert.deepEqual(labels((await page(window, { count: 1000 })).items), ["Commit 2", "Commit 1"]);
  assert.equal(state.queries.at(-1)!.ref, "refs/heads/topic");
  assert.equal(state.queries.at(-1)!.count, PAGE);

  // Without its branch the log is of every one again.
  state.head = "main";
  delete state.branches.topic;
  await changed();
  assert.equal(shownText(), "Commits in work on all branches");
});

test("the repository dropdown shows with several repositories and starts the other's log from all branches", async () => {
  const window = host.openWindow({ roots: [ROOT, OTHER] });
  const other = fake(1);
  other.branches = { dev: "c1" };
  other.head = "dev";
  await backend({ [ROOT]: fake(), [OTHER]: other });
  await show(window);
  await choose("Choose Branch", "topic");
  assert.equal(shownText(), "Commits in work on topic");
  assert.deepEqual(other.calls, []);
  const name = controls()[0].text[1];
  assert.deepEqual([name.command, name.options], ["vcs.log.chooseRepository", dropdown("Choose Repository").options]);
  await choose("Choose Repository", "other");
  assert.equal(shownText(), "Commits in other on all branches");
  assert.deepEqual(labels((await page(window)).items), ["Commit 1"]);
});

test("the branch chosen survives a restart of the backend", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const registered = await backend({ [ROOT]: fake() });
  await show(window);
  await choose("Choose Branch", "topic");
  await registered[Symbol.asyncDispose]();
  await settle();
  assert.deepEqual(labels((await page(window)).items), ["No repository"]);
  await backend({ [ROOT]: fake() });
  assert.equal(shownText(), "Commits in work on topic");
});

test("each window has its own log", async () => {
  const one = host.openWindow({ roots: [ROOT] });
  const two = host.openWindow({ roots: [OTHER] });
  const states = { [ROOT]: fake(), [OTHER]: fake(1) };
  await backend(states);
  await show(one);
  assert.deepEqual(states[OTHER]!.calls, []);
  await show(two);
  assert.deepEqual(labels((await page(one)).items), ["Commit 3", "Commit 2", "Commit 1"]);
  assert.deepEqual(labels((await page(two)).items), ["Commit 1"]);
});

test("a repository without commits says so", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake(0);
  state.branches = {};
  await backend({ [ROOT]: state });
  // Its head names no commit either.
  await show(window);
  assert.deepEqual(labels((await page(window)).items), ["No commits"]);
});

test("Show Log shows and focuses the tool window", async () => {
  host.openWindow({ roots: [ROOT] });
  await backend({ [ROOT]: fake() });
  assert.equal(await host.run("vcs.showLog"), "completed");
  assert.equal(host.view("vcs.log").visible, true);
  assert.equal(host.view("vcs.log").focuses.length, 1);
});
