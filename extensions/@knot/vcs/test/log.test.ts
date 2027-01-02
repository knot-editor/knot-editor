import assert from "node:assert/strict";
import { afterEach, beforeEach, mock, test } from "node:test";
import { diffs } from "@knot/diff";
import { languages, settings, type Disposable, type WindowTarget } from "knot";
import * as host from "knot/testing";
import { type Backend, vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { PAGE, parseFilter, REST } from "../src/log.js";
import { register } from "./backend.js";

const ROOT = "file:///work";
const OTHER = "file:///other";

type Step = { label: string; command: string; arguments: Record<string, string> };
type Steps = { previous?: Step; next?: Step };
type Query = Parameters<Backend["log"]>[0];
type Details = Awaited<ReturnType<Backend["commitDetails"]>>;
type Refs = Awaited<ReturnType<Backend["refs"]>>;

/** A repository whose commits `c<n>` to `c1` are a line, with the branches given by name. */
type Fake = { count: number; branches: Record<string, string>; head: string; /** The commit checked out without a branch. */ detached?: string; calls: string[]; queries: Query[]; details: (commit: string) => Details | Promise<Details>; /** The files without a text. */ binary?: string[] };

let started: Promise<unknown> | null = null;
/** What `@knot/diff` was asked, and the diffs whose tabs are open. */
let asked: unknown[][] = [];
let tabs = new Set<string>();
/** What each diff was last told to step to, null when it wraps, and the hunks diffs were shown at. */
let steps = new Map<string, Steps | null>();
let starts: (string | undefined)[] = [];
const settle = async () => {
  for (let turn = 0; turn < 10; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

afterEach(() => mock.timers.reset());
beforeEach(async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  host.reset();
  started = null;
  asked = [];
  tabs = new Set();
  steps = new Map();
  starts = [];
  shownTab = "log";
  await diffs.serve({
    open: ({ title, original, modified, preview, focus, steps: given, start }) => {
      const id = `diff${asked.push(["open", title, original, modified, preview, focus])}`;
      tabs.add(id);
      steps.set(id, (given as Steps | undefined) ?? null);
      starts.push(start);
      return id;
    },
    setSteps: ({ id, steps: given }) => {
      if (!tabs.has(id)) throw new Error("closed");
      steps.set(id, (given as Steps | undefined) ?? null);
    },
    setActions: () => {},
    setText: () => {},
    keep: () => void asked.push(["keep"]),
    activate: ({ id, focus, start }) => {
      if (!tabs.has(id)) throw new Error("closed");
      starts.push(start);
      asked.push(["activate", focus]);
    },
    close: (id) => void tabs.delete(id),
  });
});

const fake = (count = 3): Fake => ({ count, branches: { main: `c${count}`, topic: "c2" }, head: "main", calls: [], queries: [], details: (commit) => ({ message: `Message of ${commit}`, parent: null, files: [] }) });

async function backend(states: Record<string, Fake>): Promise<Disposable> {
  await (started ??= start());
  const registered = await register("one", {
    repositories: (root) => (root in states ? [root] : []),
    repositoryOf: (directory) => Object.keys(states).find((root) => directory === root || directory.startsWith(`${root}/`)) ?? null,
    refs: (repository): Refs => {
      const state = states[repository]!;
      state.calls.push("refs");
      const refs = Object.entries(state.branches).map(([name, commit]) => ({ id: `refs/heads/${name}`, name, kind: "branch" as const, commit }));
      return { head: state.detached === undefined ? { commit: state.branches[state.head]!, ref: `refs/heads/${state.head}` } : { commit: state.detached, ref: null }, refs };
    },
    log: (query) => {
      const state = states[query.repository]!;
      state.calls.push("log");
      state.queries.push(query);
      const tip = query.ref === undefined ? state.count : Number((state.branches[query.ref.slice("refs/heads/".length)] ?? query.ref).slice(1));
      const from = query.cursor === undefined ? tip : Number(query.cursor);
      const to = Math.max(0, from - query.count);
      const commits = [];
      for (let at = from; at > to; at -= 1) {
        commits.push({ id: `c${at}`, parents: at === 1 ? [] : [`c${at - 1}`], author: "Ada", email: "ada@example.com", date: Date.now(), summary: `Commit ${at}`, ...(query.file === undefined ? {} : { file: at === 1 ? `${query.repository}/old.txt` : query.file }) });
      }
      return { commits, cursor: to === 0 ? null : String(to) };
    },
    commitDetails: ({ repository, commit }) => states[repository]!.details(commit),
    textAt: ({ repository, commit, file }) => (states[repository]!.binary?.includes(file) ? null : `${file} at ${commit}`),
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
const sent = () => host.view("vcs.log").updates.at(-1)!.layout as unknown as { children: any[] };
/** The tabs of the tool window, none while the log is alone. */
const tabsMember = () => sent().children.find((child) => child.type === "tabs");
/** The key of the tab shown, as the tool window keeps it between updates. */
let shownTab = "log";
/** What the tab shown holds. */
const layout = (): { children: any[] } => {
  const member = tabsMember();
  return member === undefined ? sent() : member.children.find((tab: { key: string }) => tab.key === shownTab);
};
const controls = () => layout().children[0].children[0].items as any[];
const shownText = () => controls()[0].text.map((piece: { text: string }) => piece.text).join("");
const dropdown = (label: string) => controls().find((item) => item.label === label);
const choose = async (label: string, option: string) => {
  const { command, options } = dropdown(label);
  const { id } = options.find((each: { label: string }) => each.label === option);
  assert.equal(await host.run(command, { view: "vcs.log", arguments: { choice: id } }), "completed");
  await settle();
};
const invalidations = () => host.view("vcs.log.tree").invalidations;
const page = (window: WindowTarget, options?: { after?: string | null; count?: number }) => host.treePage("vcs.log.tree", window, null, { ...options, key: `commits:${shownTab}` });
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

const select = async (window: WindowTarget, commit: string | null, rest = REST) => {
  await host.selectTreeItems("vcs.log.tree", window, commit === null ? [] : [JSON.stringify(["commit", "one", ROOT, commit])], `commits:${shownTab}`);
  mock.timers.tick(rest);
  await settle();
};
const messageMember = () => layout().children[1].children[1];
/** The paragraphs under the files, the subject and the line about the commit apart. */
const message = (): string[] => {
  const { text } = messageMember().children[0].items[0];
  return typeof text === "string" ? [text] : text.map((piece: { text: string }) => piece.text.trim());
};
const files = (window: WindowTarget, parent: string | null = null) => host.treeItems("vcs.log.files", window, parent, `files:${shownTab}`);

/** A shown log of three commits, whose details `details` answers. */
async function follow(details?: Fake["details"]) {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  if (details !== undefined) state.details = details;
  await backend({ [ROOT]: state });
  await show(window);
  await page(window);
  return { window, state };
}

test("the pane shows the message and the files of the selected commit with what it did to them", async () => {
  const { window } = await follow(() => ({
    message: "Commit 2\n\nWhy it\nchanged.\n\nRefs: 1\nRefs: 2",
    parent: "c1",
    files: [
      { file: `${ROOT}/src/a.rs`, status: "modified" },
      { file: `${ROOT}/src/new.rs`, status: "renamed", oldFile: `${ROOT}/lib/old.rs` },
      { file: `${ROOT}/z.txt`, status: "deleted" },
    ],
  }));
  assert.deepEqual(message(), ["Select a commit"]);
  assert.deepEqual(await files(window), []);
  await select(window, "c2");
  const [subject, line, body] = message();
  assert.deepEqual([subject, body], ["Commit 2", "Why it changed.\n\nRefs: 1\nRefs: 2"]);
  assert.match(line!, /^Ada · .+ · c2$/);
  const button = messageMember().children[0].items[1];
  await host.run(button.command, { view: "vcs.log", arguments: button.arguments });
  assert.equal(host.clipboard(), "c2");
  const rows = await files(window);
  assert.deepEqual(rows.map((row) => row.decoration), [
    { color: "vcs.modified", badge: { text: "M" }, tooltip: "Modified" },
    { color: "vcs.renamed", badge: { text: "R" }, tooltip: "Renamed from lib/old.rs" },
    { color: "vcs.deleted", badge: { text: "D" }, tooltip: "Deleted" },
  ]);
  assert.deepEqual(rows.map((row) => row.description), ["src", "src", undefined]);
  assert.deepEqual(rows.map((row) => row.resource?.uri), [`${ROOT}/src/a.rs`, `${ROOT}/src/new.rs`, `${ROOT}/z.txt`]);

  await settings.set("vcs.changes.layout", "tree");
  const [folder] = await files(window);
  assert.deepEqual([folder!.label, folder!.resource?.uri, folder!.decoration], ["src", `${ROOT}/src`, { color: "vcs.modified" }]);
  assert.deepEqual(labels(await files(window, folder!.id)), ["a.rs", "new.rs"]);
  const before = host.view("vcs.log.files").invalidations;
  await settings.set("vcs.changes.layout", "list");
  await settle();
  assert.equal(host.view("vcs.log.files").invalidations, before + 2);

  await select(window, null);
  assert.deepEqual(message(), ["Select a commit"]);
  assert.deepEqual(await files(window), []);
  assert.deepEqual(await files(window, folder!.id), []);
});

test("only a commit the selection rests on is asked for, and a row a refresh brings back is not asked for again", async () => {
  const asked: string[] = [];
  const { window } = await follow((commit) => {
    asked.push(commit);
    return { message: commit, parent: null, files: [] };
  });
  await select(window, "c3", REST - 1);
  await select(window, "c2", REST - 1);
  assert.deepEqual(asked, []);
  await select(window, "c1");
  assert.deepEqual(asked, ["c1"]);
  assert.deepEqual(labels(await files(window)), ["No changed files"]);
  await select(window, null, 0);
  await select(window, "c1");
  assert.deepEqual(asked, ["c1"]);
});

test("a late answer does not replace the details of a newer selection", async () => {
  const answers = new Map<string, (details: Details) => void>();
  const { window } = await follow((commit) => new Promise((resolve) => answers.set(commit, resolve)));
  const answer = async (commit: string) => {
    answers.get(commit)!({ message: `Message of ${commit}`, parent: null, files: [{ file: `${ROOT}/${commit}`, status: "added" }] });
    await settle();
  };
  await select(window, "c3");
  await select(window, "c2");
  await answer("c2");
  await answer("c3");
  assert.equal(message()[0], "Message of c2");
  assert.deepEqual(labels(await files(window)), ["c2"]);

  await select(window, "c1");
  await select(window, null);
  await answer("c1");
  assert.deepEqual(message(), ["Select a commit"]);
  assert.deepEqual(await files(window), []);
});

test("each commit's message starts at its top, one without a body ends after the line about the commit, and a failure shows and can be tried again", async () => {
  let fail = true;
  const { window } = await follow((commit) => {
    if (fail) throw new Error("No such commit");
    return { message: commit, parent: null, files: [] };
  });
  const empty = messageMember().key;
  await select(window, "c3");
  assert.match(message()[0]!, /^Could not load the commit: .*No such commit/);
  assert.deepEqual(await files(window), []);
  fail = false;
  await select(window, "c3");
  assert.deepEqual([message()[0], message().length], ["c3", 2]);
  const third = messageMember().key;
  await select(window, "c2");
  assert.equal(new Set([empty, third, messageMember().key]).size, 3);
});

test("a file opens its diff in the language of its name on each side, and a second gesture shows it unless its tab was closed", async () => {
  await languages.register({ id: "rust", name: "Rust", grammar: "rust", fileExtensions: ["rs"], queries: { highlights: "" } });
  const { window } = await follow(() => ({
    message: "",
    parent: "c1",
    files: [{ file: `${ROOT}/a%20b.rs`, status: "renamed", oldFile: `${ROOT}/old.txt` }],
  }));
  await select(window, "c2");
  const [row] = await files(window);
  const run = (gesture: string) => host.run(row!.command!, { view: "vcs.log.files", arguments: { gesture, arguments: row!.arguments! } });
  const opened = (preview: boolean) => [
    "open",
    "Diff: a b.rs (c2)",
    { label: "c1", text: `${ROOT}/old.txt at c1`, language: "plaintext" },
    { label: "c2", text: `${ROOT}/a%20b.rs at c2`, language: "rust" },
    preview,
    !preview,
  ];
  // The second gesture comes while the first is still opening.
  await Promise.all([run("click"), run("doubleClick")]);
  assert.deepEqual(asked, [opened(true), ["keep"], ["activate", true]]);
  await run("rightClick");
  await run("click");
  assert.deepEqual(asked.splice(0), [opened(true), ["keep"], ["activate", true], ["activate", false]]);

  tabs.clear();
  await run("enter");
  assert.deepEqual(asked, [["keep"], opened(false)]);
});

test("the files of a root commit compare with nothing", async () => {
  const { window } = await follow(() => ({ message: "", parent: null, files: [{ file: `${ROOT}/a.txt`, status: "added" }] }));
  await select(window, "c1");
  const [row] = await files(window);
  await host.run(row!.command!, { view: "vcs.log.files", arguments: { gesture: "click", arguments: row!.arguments! } });
  assert.deepEqual(asked[0]!.slice(2, 4), [{ label: "Empty", text: "" }, { label: "c1", text: `${ROOT}/a.txt at c1`, language: "plaintext" }]);
});

const filter = async (value: string | null) => {
  host.answer("showInput", value === null ? { kind: "dismissed" } : { kind: "accepted", value, highlighted: null });
  assert.equal(await host.run("vcs.log.filter", { view: "vcs.log" }), "completed");
  await settle();
};
/** What the last page asked the backend to match. */
const matched = ({ queries }: Fake) => {
  const { message, author, file } = queries.at(-1)!;
  return { message, author, file };
};

test("a filter is an author after author:, else a text of the message", () => {
  assert.deepEqual(parseFilter("  fix: a "), { kind: "message", value: "fix: a" });
  assert.deepEqual(parseFilter("Author: Ada L"), { kind: "author", value: "Ada L" });
  assert.deepEqual([parseFilter(" "), parseFilter("author: ")], [null, null]);
});

test("a filter lists commits without a graph on the chosen branch, starts from the one before, and an empty one clears it", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await show(window);
  await choose("Choose Branch", "topic");
  assert.notEqual((await page(window)).items[0]!.graph, undefined);
  const none = { message: undefined, author: undefined, file: undefined };

  await filter("fix");
  assert.equal(shownText(), "Commits in work on topic matching fix");
  const [row] = (await page(window)).items;
  assert.deepEqual([row!.graph, row!.command], [undefined, undefined]);
  assert.deepEqual([matched(state), state.queries.at(-1)!.ref], [{ ...none, message: "fix" }, "refs/heads/topic"]);

  await filter("author:Ada");
  assert.equal(shownText(), "Commits in work on topic by Ada");
  await page(window);
  assert.deepEqual(matched(state), { ...none, author: "Ada" });

  await filter(null);
  const { value } = host.prompts().at(-1)!.options as { value: string };
  assert.equal(value, "author:Ada");
  assert.equal(shownText(), "Commits in work on topic by Ada");

  await filter("");
  assert.equal(shownText(), "Commits in work on topic");
  await page(window);
  assert.deepEqual(matched(state), none);
});

/** Shows the history of `file`, whose tab the tool window then shows. */
const history = async (window: WindowTarget, file: string) => {
  host.present(window, host.addDocument({ uri: file }));
  assert.equal(await host.run("vcs.showFileHistory"), "completed");
  await settle();
  shownTab = file;
};
/** Shows the tab `key` as a click on it does. */
const showTab = async (key: string) => {
  shownTab = key;
  assert.equal(await host.run(tabsMember().change.command, { view: "vcs.log", arguments: { choice: key } }), "completed");
  await settle();
};
const closeTab = async (key: string) => {
  const { close } = tabsMember().children.find((tab: { key: string }) => tab.key === key);
  assert.equal(await host.run(close.command, { view: "vcs.log", arguments: close.arguments }), "completed");
  await settle();
};
const A = `${ROOT}/src/a.txt`;
const B = `${ROOT}/b.txt`;

test("a file's history opens in a tab beside the hidden log, from the menus of files", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await history(window, A);
  assert.equal(host.view("vcs.log").focuses.length, 1);
  assert.deepEqual(state.calls, ["refs"]);
  for (const location of ["content", "resource"] as const) {
    const item = host.menuItems(location).find(({ command }) => command === "vcs.showFileHistory");
    assert.deepEqual(item?.when, ["resource:file"]);
  }
  assert.deepEqual(tabsMember().children.map(({ title, close }: any) => [title, close !== undefined]), [["Log", false], ["a.txt", true]]);
  assert.equal(tabsMember().selected, A);
  assert.equal(shownText(), "Commits in work on main that changed src/a.txt");
  assert.deepEqual([dropdown("Filter Commits"), dropdown("Clear Filter")], [undefined, undefined]);
  const rows = (await page(window)).items;
  assert.equal(matched(state).file, A);
  assert.deepEqual(rows.map((row) => (row.arguments as { file: string }).file), [A, A, `${ROOT}/old.txt`]);

  // The log, not shown before, asks for its commits now.
  state.calls.length = 0;
  assert.deepEqual((await host.treePage("vcs.log.tree", window, null, { key: "commits:log" })).items, []);
  assert.deepEqual(state.calls, []);
  await showTab("log");
  assert.equal(shownText(), "Commits in work on all branches");
  assert.deepEqual(state.calls, ["refs"]);
  assert.equal((await page(window)).items.length, 3);
});

test("each tab keeps its own branch, filter, and details, and a file has one", async () => {
  const { window } = await follow((commit) => ({ message: `Message of ${commit}`, parent: null, files: [{ file: `${ROOT}/${commit}`, status: "added" }] }));
  await filter("fix");
  await select(window, "c3");
  await history(window, A);
  await choose("Choose Branch", "topic");
  await page(window);
  await select(window, "c2");
  await history(window, B);
  assert.equal(shownText(), "Commits in work on main that changed b.txt");
  assert.deepEqual(message(), ["Select a commit"]);

  await history(window, A);
  assert.deepEqual(tabsMember().children.map(({ title }: any) => title), ["Log", "a.txt", "b.txt"]);
  assert.equal(tabsMember().selected, A);
  assert.equal(shownText(), "Commits in work on topic that changed src/a.txt");
  assert.equal(message()[0], "Message of c2");
  assert.deepEqual(labels(await files(window)), ["c2"]);
  await showTab("log");
  assert.equal(shownText(), "Commits in work on all branches matching fix");
  assert.equal(message()[0], "Message of c3");
  assert.deepEqual(labels(await files(window)), ["c3"]);
});

test("a history starts on the current branch, stays on it, and offers single branches only", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await history(window, A);
  await page(window);
  assert.equal(state.queries.at(-1)!.ref, "refs/heads/main");
  assert.deepEqual(dropdown("Choose Branch").options.map(({ label }: any) => label), ["main", "topic"]);

  state.head = "topic";
  await changed();
  assert.equal(shownText(), "Commits in work on main that changed src/a.txt");
  // Without its branch it is of the current one.
  delete state.branches.main;
  await changed();
  assert.equal(shownText(), "Commits in work on topic that changed src/a.txt");
});

test("a history on a detached HEAD starts from its commit, which its branches do not replace", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  state.detached = "c2";
  await backend({ [ROOT]: state });
  await history(window, A);
  assert.equal(shownText(), "Commits in work on c2 that changed src/a.txt");
  await page(window);
  assert.equal(state.queries.at(-1)!.ref, "c2");
  assert.deepEqual(dropdown("Choose Branch").options.map(({ label, selected }: any) => [label, selected]), [["c2", true], ["main", undefined], ["topic", undefined]]);
  await choose("Choose Branch", "topic");
  assert.equal(shownText(), "Commits in work on topic that changed src/a.txt");
  await choose("Choose Branch", "c2");
  assert.equal(shownText(), "Commits in work on c2 that changed src/a.txt");
});

test("closing a shown history shows the next tab, and the log alone has no tabs", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend({ [ROOT]: fake() });
  await show(window);
  assert.equal(tabsMember(), undefined);
  await history(window, A);
  await history(window, B);
  await showTab(A);
  await closeTab(A);
  assert.deepEqual([tabsMember().selected, tabsMember().children.length], [B, 2]);
  await history(window, A);
  // Closing a tab that is not shown selects nothing.
  await closeTab(B);
  assert.deepEqual([tabsMember().selected, tabsMember().children.length], [undefined, 2]);
  await closeTab(A);
  assert.equal(tabsMember(), undefined);
  assert.equal(shownText(), "Commits in work on all branches");
});

test("only the tab shown asks the backend, and another refreshes once when shown if something changed", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  await backend({ [ROOT]: state });
  await show(window);
  await page(window);
  await history(window, A);
  await page(window);
  state.calls.length = 0;
  await showTab("log");
  assert.deepEqual(state.calls, []);
  const { invalidated } = host.view("vcs.log.tree");
  invalidated.length = 0;
  state.count = 4;
  state.branches.main = "c4";
  await changed();
  await changed();
  assert.deepEqual(state.calls, ["refs", "refs"]);
  assert.deepEqual(invalidated.map(({ key }) => key), ["commits:log"]);
  await showTab(A);
  assert.deepEqual(state.calls, ["refs", "refs", "refs"]);
  assert.deepEqual(invalidated.map(({ key }) => key), ["commits:log", `commits:${A}`]);
  await showTab("log");
  assert.deepEqual(state.calls, ["refs", "refs", "refs"]);
});

test("a file's history is of its repository, even one no root is in, and offers no other", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend({ [ROOT]: fake(), [OTHER]: fake(1) });
  await show(window);
  await history(window, `${OTHER}/a.txt`);
  assert.equal(shownText(), "Commits in other on main that changed a.txt");
  assert.equal(dropdown("Choose Repository"), undefined);
  await showTab("log");
  assert.equal(shownText(), "Commits in work on all branches");
});

test("a commit of a file's history opens the file's diff, asking what the commit did to it once", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const state = fake();
  const asks: string[] = [];
  state.details = (commit) => {
    asks.push(commit);
    return { message: "", parent: "c0", files: [{ file: `${ROOT}/b.txt`, status: "added" }, { file: `${ROOT}/a.txt`, status: "renamed", oldFile: `${ROOT}/old.txt` }] };
  };
  await backend({ [ROOT]: state });
  await history(window, `${ROOT}/a.txt`);
  const [row] = (await page(window)).items;
  const run = (gesture: string) => host.run(row!.command!, { view: "vcs.log.tree", arguments: { gesture, arguments: row!.arguments! } });
  await Promise.all([run("click"), run("doubleClick")]);
  assert.deepEqual(asked, [
    [
      "open",
      "Diff: a.txt (c3)",
      { label: "c0", text: `${ROOT}/old.txt at c0`, language: "plaintext" },
      { label: "c3", text: `${ROOT}/a.txt at c3`, language: "plaintext" },
      true,
      false,
    ],
    ["keep"],
    ["activate", true],
  ]);
  assert.deepEqual(asks, ["c3"]);
});

test("the diff follows the selection in a file's history only, once it rests", async () => {
  const { window } = await follow(() => ({ message: "", parent: "c0", files: [{ file: `${ROOT}/a.txt`, status: "modified" }] }));
  await select(window, "c3");
  assert.equal(asked.length, 0);
  await history(window, `${ROOT}/a.txt`);
  await page(window);
  await select(window, "c2", REST - 1);
  assert.equal(asked.length, 0);
  await select(window, "c2");
  assert.deepEqual(asked.map(([call, title, , , preview, focus]) => [call, title, preview, focus]), [["open", "Diff: a.txt (c2)", true, false]]);
});

/** The files the diff `id` steps to, null when it wraps. */
const around = (id: string) => {
  const given = steps.get(id);
  return given == null ? null : [given.previous?.label, given.next?.label];
};
const titles = () => asked.filter(([call]) => call === "open").map(([, title]) => title);
const open = async (window: WindowTarget, name: string) => {
  const row = (await files(window)).find(({ resource }) => resource?.uri === `${ROOT}/${name}`)!;
  await host.run(row.command!, { view: "vcs.log.files", arguments: { gesture: "click", arguments: row.arguments! } });
};
/** Takes a step of the diff `id`. */
const step = async (window: WindowTarget, id: string, direction: "previous" | "next") => {
  const { command, arguments: args } = steps.get(id)![direction]!;
  assert.equal(await host.run(command, { window, arguments: args }), "completed");
};

test("a diff opened from a commit's files steps through them in the order listed, renamed and deleted ones too, and selects the row", async () => {
  const { window } = await follow(() => ({
    message: "",
    parent: "c1",
    files: [
      { file: `${ROOT}/z.txt`, status: "deleted" },
      { file: `${ROOT}/m.txt`, status: "renamed", oldFile: `${ROOT}/0.txt` },
      { file: `${ROOT}/a.txt`, status: "added" },
    ],
  }));
  await select(window, "c2");
  await open(window, "a.txt");
  assert.deepEqual(around("diff1"), [undefined, "m.txt"]);
  await step(window, "diff1", "next");
  assert.deepEqual(asked[1], ["open", "Diff: m.txt (c2)", { label: "c1", text: `${ROOT}/0.txt at c1`, language: "plaintext" }, { label: "c2", text: `${ROOT}/m.txt at c2`, language: "plaintext" }, true, true]);
  assert.deepEqual(around("diff2"), ["a.txt", "z.txt"]);
  await step(window, "diff2", "next");
  assert.deepEqual(asked[2]!.slice(1, 4), ["Diff: z.txt (c2)", { label: "c1", text: `${ROOT}/z.txt at c1`, language: "plaintext" }, { label: "Empty", text: "" }]);
  assert.deepEqual(around("diff3"), ["m.txt", undefined]);
  // The diff open for the file before is shown again.
  await step(window, "diff3", "previous");
  assert.deepEqual(asked.slice(3), [["activate", true]]);
  assert.deepEqual(starts, [undefined, "firstHunk", "firstHunk", "lastHunk"]);
  assert.deepEqual(host.view("vcs.log.files").reveals, ["m", "z", "m"].map((name) => [JSON.stringify(["file", "one", ROOT, "c2", `${ROOT}/${name}.txt`])]));
});

test("a step skips a commit's binary files, and says so where none is left", async () => {
  const { window, state } = await follow(() => ({
    message: "",
    parent: "c1",
    files: ["a.txt", "b.png", "c.txt", "d.png"].map((name) => ({ file: `${ROOT}/${name}`, status: "modified" as const })),
  }));
  state.binary = [`${ROOT}/b.png`, `${ROOT}/d.png`];
  await select(window, "c2");
  await open(window, "a.txt");
  await step(window, "diff1", "next");
  await step(window, "diff2", "next");
  assert.deepEqual(titles(), ["Diff: a.txt (c2)", "Diff: c.txt (c2)"]);
  assert.deepEqual(host.shownMessages().map(({ text }) => text), ["Last difference in the last file"]);
});

test("a step selects no row once another commit's files are shown", async () => {
  const { window } = await follow(() => ({ message: "", parent: "c0", files: ["a.txt", "b.txt"].map((name) => ({ file: `${ROOT}/${name}`, status: "modified" as const })) }));
  await select(window, "c2");
  await open(window, "a.txt");
  await select(window, "c3");
  await step(window, "diff1", "next");
  assert.deepEqual(titles(), ["Diff: a.txt (c2)", "Diff: b.txt (c2)"]);
  assert.deepEqual(host.view("vcs.log.files").reveals, []);
});

test("a change of layout orders the steps of an open diff again", async () => {
  const { window } = await follow(() => ({ message: "", parent: "c1", files: ["a.txt", "m.txt", "src/z.txt"].map((name) => ({ file: `${ROOT}/${name}`, status: "modified" as const })) }));
  await select(window, "c2");
  await open(window, "m.txt");
  assert.deepEqual(around("diff1"), ["a.txt", "z.txt"]);
  await settings.set("vcs.changes.layout", "tree");
  await settle();
  assert.deepEqual(around("diff1"), ["a.txt", undefined]);
});

test("a diff opened from a file's history does not step, and the latest way it was opened decides", async () => {
  const { window } = await follow(() => ({ message: "", parent: "c0", files: ["a.txt", "b.txt"].map((name) => ({ file: `${ROOT}/${name}`, status: "modified" as const })) }));
  await history(window, `${ROOT}/a.txt`);
  const [row] = (await page(window)).items;
  const fromHistory = () => host.run(row!.command!, { view: "vcs.log.tree", arguments: { gesture: "click", arguments: row!.arguments! } });
  await fromHistory();
  assert.equal(around("diff1"), null);
  await select(window, "c3");
  await open(window, "a.txt");
  assert.deepEqual(around("diff1"), [undefined, "b.txt"]);
  await fromHistory();
  assert.equal(around("diff1"), null);
  assert.equal(titles().length, 1);
});
