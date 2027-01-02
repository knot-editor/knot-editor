import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { diffs } from "@knot/diff";
import { commands, settings } from "knot";
import type { TreeItem } from "knot";
import * as host from "knot/testing";
import { vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { register } from "./backend.js";
import { fileOrder, folderChildren, idOf, listChildren, parseId } from "../src/rows.js";
import type { Group, GroupAction } from "../src/status.js";

const ROOT = "file:///work";
const REPOSITORY = { backend: "one", root: ROOT };
const VIEW = "vcs.changes.tree";

type Side = { label: string; text: string };
type Baseline = { text: string; staged?: string } | null;
type Entry = { file: string; status: "added" | "modified" | "deleted" | "renamed" | "untracked" | "conflicted" };
type Step = { label: string; command: string; arguments: { file: string } };
type Steps = { previous?: Step; next?: Step };
type Shown = {
  options: { start?: string; original: Side; modified: { label: string; document?: string; text?: string }; preview?: boolean; focus?: boolean; actions?: { label: string; icon: string; command: string; arguments?: unknown }[] };
  actions?: { label: string; icon: string; command: string; arguments?: unknown }[];
  original: string;
  /** The label the original side was last given with `setText`. */
  label?: string;
  staged?: string;
  closed: boolean;
  kept: boolean;
  /** The labels of the files it steps to, null when it wraps. */
  steps: Steps | null;
  /** The hunk each `activate` with a `start` asked for. */
  starts: string[];
  /** The `focus` option of each `activate`. */
  activations: (boolean | undefined)[];
};

let started: Promise<unknown> | null = null;
const running = () => (started ??= start());
let shown: Shown[] = [];

beforeEach(async () => {
  host.reset();
  started = null;
  shown = [];
  await diffs.serve({
    open: (options) => {
      shown.push({ options: options as Shown["options"], original: (options.original as Side).text, closed: false, kept: false, activations: [], starts: [], steps: (options.steps as Steps | undefined) ?? null });
      return `diff-${shown.length}`;
    },
    setText: ({ id, side, text, label }) => {
      const diff = shown[Number(id.slice(5)) - 1]!;
      if (diff.closed) throw new Error("closed");
      if (side === "original") {
        diff.original = text;
        if (label !== undefined) diff.label = label;
      }
      if (side === "staged") diff.staged = text;
    },
    setSteps: ({ id, steps }) => {
      const diff = shown[Number(id.slice(5)) - 1]!;
      if (diff.closed) throw new Error("closed");
      diff.steps = (steps as Steps | undefined) ?? null;
    },
    setActions: ({ id, actions }) => {
      shown[Number(id.slice(5)) - 1]!.actions = actions as Shown["actions"] & object;
    },
    keep: (id) => {
      shown[Number(id.slice(5)) - 1]!.kept = true;
    },
    activate: ({ id, focus, start }) => {
      const diff = shown[Number(id.slice(5)) - 1]!;
      if (diff.closed) throw new Error("closed");
      diff.activations.push(focus);
      if (start !== undefined) diff.starts.push(start);
    },
    close: (id) => {
      shown[Number(id.slice(5)) - 1]!.closed = true;
    },
  });
});

const settle = async () => {
  for (let turn = 0; turn < 8; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

type Answers = { groups: Group[]; files?: Entry[]; baseline?: (file: string) => Baseline | Promise<Baseline>; ref?: string; hold?: Promise<void> };

const STAGE: GroupAction = { label: "Stage", icon: "git.stage", command: "git.stage", on: ["file", "folder", "group"] as const, showOnHover: true };
const DISCARD: GroupAction = { label: "Discard All Changes", icon: "git.discard", command: "git.discard", on: ["file"], showOnHover: true };
const DISCARD_WITH_STAGED: GroupAction = { label: "Discard Including Staged", command: "git.discardWithStaged", on: ["file"], menuOnly: true };

async function backend(id: string, answers: Answers, root = ROOT) {
  await running();
  const serving = await register(id, {
    repositories: () => [root],
    baseline: ({ file }) => (answers.baseline ?? (() => null))(file),
    status: async () => {
      await answers.hold;
      return { files: answers.files ?? [], groups: answers.groups as never, ref: { label: answers.ref ?? "main" } };
    },
  });
  await settle();
  return serving;
}

const topRows = (window: ReturnType<typeof host.openWindow>) => host.treeItems(VIEW, window);
const HEADER = idOf(["repository", "one", ROOT]);
/** The top-level rows of a lone repository, below its header. */
const rootRows = async (window: ReturnType<typeof host.openWindow>) => (await topRows(window)).filter((row) => row.id !== HEADER);
/** Shows the folders of the tree layout rather than the default flat list. */
const treeLayout = () => settings.set("vcs.changes.layout", "tree");
const labels = (items: TreeItem[]) => items.map((item) => item.label);

const group = (id: string, label: string, files: string[], actions: GroupAction[] = []): Group => ({ id, label, files, actions });

test("a repository's non-empty groups are the top level, each with its file count", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", {
    groups: [group("staged", "Staged", []), group("unstaged", "Unstaged", [`${ROOT}/a.txt`, `${ROOT}/src/b.txt`]), group("untracked", "Untracked", [`${ROOT}/c.txt`])],
  });
  const rows = await rootRows(window);
  assert.deepEqual(labels(rows), ["Unstaged", "Untracked"]);
  assert.deepEqual(rows.map((row) => row.statusText), ["2", "1"]);
  assert.deepEqual(parseId(rows[0]!.id), ["group", "one", ROOT, "unstaged"]);
  assert.deepEqual(rows.map((row) => [row.kind, row.groupStyle, row.selectable, row.collapsibleState]), [["group", "bold", true, "expanded"], ["group", "bold", true, "expanded"]]);
});

test("the changes tree leaves the shared file items out of its row menus", async () => {
  host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [] });
  const content = host.view(VIEW).contribution.content;
  assert.equal(content?.kind === "tree" && content.resourceMenu, false);
});

test("a lone repository is a header over its groups that does not collapse, its ref refreshed when it changes", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const answers: Answers = { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])], ref: "main ↑1" };
  await backend("one", answers);
  const [header, ...others] = await topRows(window);
  assert.deepEqual(
    [header!.id, header!.label, header!.header, header!.bold, header!.icon, header!.collapsibleState, header!.selectable, header!.statusText],
    [HEADER, "work", true, true, undefined, "none", false, "⎇ main ↑1"],
  );
  assert.deepEqual(labels(others), ["Unstaged"]);
  answers.ref = "dev";
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  assert.equal((await topRows(window))[0]!.statusText, "⎇ dev");
});

test("a busy repository's header shows the operation beside a spinner until it is cleared", async () => {
  const window = host.openWindow({ roots: [ROOT, "file:///other"] });
  await backend("one", { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])] });
  await backend("two", { groups: [] }, "file:///other");
  const client = await vcs.client();
  await client.busy({ backend: "one", repository: ROOT, label: "Committing…" });
  await settle();
  const rows = await topRows(window);
  assert.deepEqual(rows.map((row) => [row.label, row.statusText, row.loading]), [
    ["work", "Committing…", true],
    ["other", "⎇ main", undefined],
  ]);
  await client.busy({ backend: "one", repository: ROOT, label: null });
  await settle();
  assert.deepEqual((await topRows(window)).map((row) => [row.statusText, row.loading]), [["⎇ main", undefined], ["⎇ main", undefined]]);
});

test("a lone busy repository's header shows the operation beside a spinner", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])] });
  await (await vcs.client()).busy({ backend: "one", repository: ROOT, label: "Pushing…" });
  await settle();
  const [header] = await topRows(window);
  assert.deepEqual([header!.statusText, header!.loading], ["Pushing…", true]);
});

test("a window without a repository shows one row, and a clean repository says so", async () => {
  const bare = host.openWindow({ roots: [] });
  await running();
  assert.deepEqual(labels(await topRows(bare)), ["No repository"]);

  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [group("staged", "Staged", [])] });
  assert.deepEqual(labels(await rootRows(window)), ["No changes"]);
});

test("a repository whose status is being pulled shows loading until the groups arrive", async () => {
  let release = () => {};
  const hold = new Promise<void>((resolve) => (release = resolve));
  const window = host.openWindow({ roots: [ROOT] });
  const pending = backend("one", { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])], hold });
  await settle();
  const waiting = await rootRows(window);
  assert.deepEqual(waiting.map((row) => [row.label, row.loading]), [["Loading changes…", true]]);
  release();
  await pending;
  await settle();
  const shown = await rootRows(window);
  assert.deepEqual(labels(shown), ["Unstaged"]);
  assert.ok(!shown[0]!.loading);
});

test("several repositories are rows named after their roots, with their groups under them", async () => {
  const window = host.openWindow({ roots: [ROOT, "file:///other"] });
  await backend("one", { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])] });
  await backend("two", { groups: [group("staged", "Staged", [`file:///other/x.txt`])] }, "file:///other");
  const rows = await topRows(window);
  assert.ok(rows.length >= 2);
  const first = rows[0]!;
  assert.equal(first.label, "work");
  assert.deepEqual([first.header, first.icon, first.collapsibleState, first.statusText], [true, undefined, "expanded", "⎇ main"]);
  assert.deepEqual(labels(await host.treeItems(VIEW, window, first.id)), ["Unstaged"]);
});

test("the tree layout nests files in folders, folders first, and lists a single entry folder without children", async () => {
  const files = [`${ROOT}/z.txt`, `${ROOT}/src/b/deep.rs`, `${ROOT}/src/a.rs`, `${ROOT}/vendor/`];
  const unstaged = group("unstaged", "Unstaged", files);
  const top = await folderChildren(REPOSITORY, unstaged, ROOT, false);
  assert.deepEqual(labels(top), ["src", "vendor", "z.txt"]);
  assert.equal(top[0]!.collapsibleState, "expanded");
  assert.deepEqual(top[0]!.resource, { uri: `${ROOT}/src`, kind: "folder" });
  assert.equal(top[1]!.collapsibleState, "none");
  const src = await folderChildren(REPOSITORY, unstaged, `${ROOT}/src`, false);
  assert.deepEqual(labels(src), ["b", "a.rs"]);
  assert.deepEqual(labels(await folderChildren(REPOSITORY, unstaged, `${ROOT}/src/b`, false)), ["deep.rs"]);
});

test("a chain of folders holding one folder joins into one row for the deepest folder", async () => {
  const unstaged = group("unstaged", "Unstaged", [`${ROOT}/src/main/java/A.java`, `${ROOT}/src/main/java/B.java`], [STAGE, { label: "Discard", command: "git.discard", on: ["folder"] as const }]);
  const [row] = await folderChildren(REPOSITORY, unstaged, ROOT, true);
  assert.equal(row!.label, "src/main/java");
  assert.equal(row!.id, idOf(["folder", "one", ROOT, "unstaged", `${ROOT}/src/main/java`]));
  assert.deepEqual(row!.resource, { uri: `${ROOT}/src/main/java`, kind: "folder" });
  assert.deepEqual(row!.icon, { folder: "src" });
  assert.deepEqual(row!.actions![0]!.arguments, { repository: ROOT, group: "unstaged", path: `${ROOT}/src/main/java` });
});

test("a folder with a changed file of its own does not join, and the chain ends at a single entry folder", async () => {
  const unstaged = group("unstaged", "Unstaged", [`${ROOT}/a/top.rs`, `${ROOT}/a/b/c.rs`, `${ROOT}/x/y/vendor/`]);
  const top = await folderChildren(REPOSITORY, unstaged, ROOT, true);
  assert.deepEqual(labels(top), ["a", "x/y/vendor"]);
  assert.equal(top[1]!.collapsibleState, "none");
  assert.deepEqual(labels(await folderChildren(REPOSITORY, unstaged, `${ROOT}/a`, true)), ["b", "top.rs"]);
});

test("nothing joins with compact folders off", async () => {
  const unstaged = group("unstaged", "Unstaged", [`${ROOT}/src/main/A.java`]);
  assert.deepEqual(labels(await folderChildren(REPOSITORY, unstaged, ROOT, false)), ["src"]);
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [unstaged] });
  await treeLayout();
  await settings.set("vcs.changes.compactFolders", false);
  const [groupRow] = await rootRows(window);
  assert.deepEqual(labels(await host.treeItems(VIEW, window, groupRow!.id)), ["src"]);
  await settings.set("vcs.changes.compactFolders", true);
  assert.deepEqual(labels(await host.treeItems(VIEW, window, groupRow!.id)), ["src/main"]);
});

test("groups and repositories never join", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [group("unstaged", "Unstaged", [`${ROOT}/a/b/c.rs`])] });
  await treeLayout();
  const [groupRow] = await rootRows(window);
  assert.equal(groupRow!.label, "Unstaged");
  assert.deepEqual(labels(await host.treeItems(VIEW, window, groupRow!.id)), ["a/b"]);
});

test("the list layout is one ordered list, each file with its directory beside it and its status color only on the badge", () => {
  const unstaged = group("unstaged", "Unstaged", [`${ROOT}/z.txt`, `${ROOT}/src/b%20c.rs`, `${ROOT}/src/a.rs`]);
  const rows = listChildren(REPOSITORY, unstaged);
  assert.deepEqual(labels(rows), ["a.rs", "b c.rs", "z.txt"]);
  assert.deepEqual(rows.map((row) => [row.description, row.detail]), [["src", undefined], ["src", undefined], [undefined, undefined]]);
  assert.deepEqual(rows.map((row) => row.decorationColor), ["badge", "badge", "badge"]);
});

test("a deleted file's name is muted and struck through in either layout", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const files = [`${ROOT}/gone.txt`, `${ROOT}/kept.txt`];
  await backend("one", {
    groups: [group("unstaged", "Unstaged", files)],
    files: [{ file: files[0]!, status: "deleted" }, { file: files[1]!, status: "modified" }],
  });
  const [groupRow] = await rootRows(window);
  const struck = [[{ text: "gone.txt", color: "text.muted", strikethrough: true }], "kept.txt"];
  assert.deepEqual(labels(await host.treeItems(VIEW, window, groupRow!.id)), struck);
  await treeLayout();
  assert.deepEqual(labels(await host.treeItems(VIEW, window, groupRow!.id)), struck);
});

test("a file row carries its resource, ID, activation, and the actions of the backend then the menu", async () => {
  const unstaged = group("unstaged", "Unstaged", [`${ROOT}/a.txt`], [STAGE, DISCARD_WITH_STAGED, { label: "Stage All", command: "git.stage", on: ["group"] as const }]);
  const [file] = await folderChildren(REPOSITORY, unstaged, ROOT, false);
  assert.equal(file!.id, idOf(["file", "one", ROOT, "unstaged", `${ROOT}/a.txt`]));
  assert.deepEqual(file!.resource, { uri: `${ROOT}/a.txt`, kind: "file" });
  assert.equal(file!.command, "vcs.showFileChanges");
  assert.deepEqual(file!.arguments, { backend: "one", repository: ROOT, group: "unstaged", file: `${ROOT}/a.txt` });
  assert.deepEqual(
    file!.actions!.map((action) => action.label),
    ["Stage", "Discard Including Staged", "Show Diff", "Open File", "Reveal in Explorer"],
  );
  assert.equal(file!.actions!.at(-1)!.command, "explorer.reveal-active-file");
  const stage = file!.actions![0]!;
  assert.deepEqual(stage.arguments, { repository: ROOT, group: "unstaged", path: `${ROOT}/a.txt` });
  assert.equal(stage.showOnHover, true);
  assert.equal(file!.actions![1]!.menuOnly, true);
});

test("group and folder rows run the actions meant for them with the repository root or the folder as path", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const unstaged = group("unstaged", "Unstaged", [`${ROOT}/src/a.rs`], [{ ...STAGE, on: ["file", "folder"], multiple: true }, { label: "Stage All", command: "git.stage", on: ["group"] as const }]);
  await backend("one", { groups: [unstaged] });
  await treeLayout();
  const [header] = await rootRows(window);
  assert.deepEqual(header!.actions!.map((action) => action.label), ["Stage All"]);
  assert.deepEqual(header!.actions![0]!.arguments, { repository: ROOT, group: "unstaged", path: ROOT });
  const [folder] = await host.treeItems(VIEW, window, header!.id);
  assert.deepEqual(folder!.actions![0]!.arguments, { repository: ROOT, group: "unstaged", path: `${ROOT}/src` });
  assert.deepEqual([header!.actions![0]!.multiple, folder!.actions![0]!.multiple], [undefined, true]);
});

test("the layout setting switches the rows of a group, and the toggle command flips it", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [group("unstaged", "Unstaged", [`${ROOT}/src/a.rs`])] });
  const [header] = await rootRows(window);
  assert.deepEqual(labels(await host.treeItems(VIEW, window, header!.id)), ["a.rs"]);
  assert.equal(await host.run("vcs.changes.toggleLayout"), "completed");
  assert.equal(await settings.get("vcs.changes.layout"), "tree");
  assert.deepEqual(labels(await host.treeItems(VIEW, window, header!.id)), ["src"]);
  await host.run("vcs.changes.toggleLayout");
  assert.equal(await settings.get("vcs.changes.layout"), "list");
});

test("the view is invalidated when a snapshot arrives, and shows what the backend then reports", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const answers: Answers = { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])] };
  await backend("one", answers);
  await rootRows(window);
  const before = host.view(VIEW).invalidated.length;
  answers.groups = [group("unstaged", "Unstaged", [`${ROOT}/a.txt`, `${ROOT}/b.txt`])];
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  assert.ok(host.view(VIEW).invalidated.length > before);
  const [header] = await rootRows(window);
  assert.equal(header!.statusText, "2");
});

test("changed resolves once the changes view has been invalidated for the new groups", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const answers: Answers = { groups: [group("unstaged", "Unstaged", [`${ROOT}/a.txt`])] };
  await backend("one", answers);
  await rootRows(window);
  const before = host.view(VIEW).invalidated.length;
  answers.groups = [group("staged", "Staged", [`${ROOT}/a.txt`])];
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  assert.ok(host.view(VIEW).invalidated.length > before);
  assert.deepEqual(labels(await rootRows(window)), ["Staged"]);
});

const showArguments = (groupId: string, file: string) => ({ backend: "one", repository: ROOT, group: groupId, file });
const FILE = `${ROOT}/a.txt`;

test("a click opens a preview diff that leaves the focus in the tree, and double click and Enter a regular one", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const id = host.addDocument({ uri: FILE, text: "new\n", language: "markdown" });
  await backend("one", {
    groups: [group("staged", "Staged", [FILE])],
    files: [{ file: FILE, status: "modified" }],
    baseline: () => ({ text: "old\n" }),
  });
  const gesture = (name: string) => ({ gesture: name, arguments: showArguments("staged", FILE) });
  await host.run("vcs.showFileChanges", { window, view: VIEW, arguments: gesture("middleClick") });
  assert.equal(shown.length, 0);
  await host.run("vcs.showFileChanges", { window, view: VIEW, arguments: gesture("click") });
  assert.equal(shown.length, 1);
  assert.equal(shown[0]!.options.preview, true);
  assert.equal(shown[0]!.options.focus, false);
  assert.deepEqual(shown[0]!.options.original, { label: "main", text: "old\n", language: "markdown" });
  assert.deepEqual(shown[0]!.options.modified, { label: "Working Copy", document: id });
  // The row whose diff is open shows it, and a double click keeps it.
  await host.run("vcs.showFileChanges", { window, view: VIEW, arguments: gesture("click") });
  assert.deepEqual([shown.length, shown[0]!.activations, shown[0]!.kept], [1, [false], false]);
  await host.run("vcs.showFileChanges", { window, view: VIEW, arguments: gesture("doubleClick") });
  assert.deepEqual([shown.length, shown[0]!.activations, shown[0]!.kept], [1, [false, undefined], true]);
  // A preview replaced by another is opened again.
  shown[0]!.closed = true;
  await host.run("vcs.showFileChanges", { window, view: VIEW, arguments: gesture("enter") });
  assert.equal(shown.length, 2);
  assert.equal(shown[1]!.options.preview, undefined);
  assert.equal(shown[1]!.options.focus, undefined);
});

test("every group opens the same tab of the file, with staged hunks in the staged text", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  await backend("one", {
    groups: [group("staged", "Staged", [FILE]), group("unstaged", "Unstaged", [FILE])],
    files: [{ file: FILE, status: "modified" }],
    baseline: () => ({ text: "old\n", staged: "mid\n" }),
  });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("staged", FILE) });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  assert.equal(shown.length, 1);
  assert.deepEqual(shown[0]!.activations, [undefined]);
  assert.equal((shown[0]!.options as { staged?: string }).staged, "mid\n");
});

test("staging updates the open diff in place and never closes it", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  const answers: Answers = {
    groups: [group("unstaged", "Unstaged", [FILE])],
    files: [{ file: FILE, status: "modified" }],
    baseline: () => ({ text: "old\n" }),
  };
  await backend("one", answers);
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  // Staged: the file changes group and the baseline gains staged text.
  answers.groups = [group("staged", "Staged", [FILE])];
  answers.baseline = () => ({ text: "old\n", staged: "new\n" });
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  assert.equal(shown.length, 1);
  assert.equal(shown[0]!.closed, false);
  assert.equal(shown[0]!.staged, "new\n");
  // The baseline follows a new commit.
  answers.baseline = () => ({ text: "new\n" });
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  assert.deepEqual([shown.length, shown[0]!.closed, shown[0]!.original], [1, false, "new\n"]);
});

test("a change that arrives while a diff opens reaches it", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  const answers: Answers = {
    groups: [group("unstaged", "Unstaged", [FILE])],
    files: [{ file: FILE, status: "modified" }],
  };
  await backend("one", answers);
  // The diff's baseline answer is held until the change has arrived.
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  answers.baseline = async () => {
    await held;
    return { text: "old\n" };
  };
  const showing = host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  await settle();
  answers.baseline = () => ({ text: "new\n" });
  const changed = (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  release();
  await showing;
  await changed;
  await settle();
  assert.deepEqual([shown.length, shown[0]!.original], [1, "new\n"]);
});

test("a deleted file shows an empty modified side, an untracked one an empty original", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const gone = `${ROOT}/gone.txt`;
  host.addDocument({ uri: FILE, text: "new\n" });
  await backend("one", {
    groups: [group("unstaged", "Unstaged", [gone]), group("untracked", "Untracked", [FILE])],
    files: [
      { file: gone, status: "deleted" },
      { file: FILE, status: "untracked" },
    ],
    baseline: (file) => (file === gone ? { text: "old\n" } : null),
  });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", gone) });
  assert.deepEqual(shown[0]!.options.original, { label: "main", text: "old\n" });
  assert.deepEqual(shown[0]!.options.modified, { label: "Working Copy", text: "" });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("untracked", FILE) });
  assert.equal(shown[1]!.options.original.label, "Empty");
  assert.equal(shown[1]!.options.original.text, "");
  assert.equal(shown[1]!.options.modified.document !== undefined, true);
});

test("a file without a diff says so and opens nothing", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [group("staged", "Staged", [FILE])] });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("staged", FILE) });
  assert.equal(shown.length, 0);
});

test("an untracked file that is not text has no diff", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  await backend("one", { groups: [group("untracked", "Untracked", [FILE])], files: [{ file: FILE, status: "untracked" }] });
  host.failNext("documents.load", "ProviderFailure");
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("untracked", FILE) });
  assert.equal(shown.length, 0);
  assert.deepEqual(host.shownMessages().map(({ text }) => text), ["No changes to show for this file."]);
});

test("the diff's toolbar actions are the backend's hover file actions, then open, and follow the file's group", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  const UNSTAGE: GroupAction = { label: "Unstage", icon: "git.unstage", command: "git.unstage", on: ["file", "folder"], showOnHover: true, multiple: true };
  const answers: Answers = {
    groups: [group("unstaged", "Unstaged", [FILE], [STAGE, DISCARD, DISCARD_WITH_STAGED])],
    files: [{ file: FILE, status: "modified" }],
    baseline: () => ({ text: "old\n" }),
  };
  await backend("one", answers);
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  const tail = [
    { label: "Open File", icon: "vcs.openFile", command: "vcs.changes.openFile", arguments: { uri: FILE } },
    {
      label: "Compare with Staged",
      icon: "vcs.compareStaged",
      command: "vcs.toggleDiffBase",
      arguments: { backend: "one", repository: ROOT, file: FILE },
      toggled: false,
      placement: "end",
    },
  ];
  assert.deepEqual(shown[0]!.options.actions, [
    { label: "Stage", icon: "git.stage", command: "git.stage", arguments: { repository: ROOT, group: "unstaged", path: FILE } },
    { label: "Discard All Changes", icon: "git.discard", command: "git.discard", arguments: { repository: ROOT, group: "unstaged", path: FILE } },
    ...tail,
  ]);
  // Staging moves the file to the Staged group, so the toolbar offers to unstage it.
  answers.groups = [group("staged", "Staged", [FILE], [UNSTAGE])];
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  assert.deepEqual(shown[0]!.actions, [
    { label: "Unstage", icon: "git.unstage", command: "git.unstage", arguments: [{ repository: ROOT, group: "staged", path: FILE }] },
    ...tail,
  ]);
});

test("the diff base setting picks what a file's diff compares with, and a request's base overrides it", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  const second = `${ROOT}/b.txt`;
  host.addDocument({ uri: second, text: "new\n" });
  await backend("one", {
    groups: [group("unstaged", "Unstaged", [FILE, second])],
    files: [{ file: FILE, status: "modified" }, { file: second, status: "modified" }],
    baseline: () => ({ text: "old\n", staged: "mid\n" }),
  });
  await settings.set("vcs.diff.base", "index");
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  assert.deepEqual(shown[0]!.options.original, { label: "Staged", text: "mid\n", language: "plaintext" });
  // Nothing is dimmed against the staged text.
  assert.equal((shown[0]!.options as { staged?: string }).staged, undefined);
  assert.equal((shown[0]!.options.actions!.at(-1) as { toggled?: boolean }).toggled, true);
  await host.run("vcs.showFileChanges", { window, arguments: { ...showArguments("unstaged", second), base: "head" } });
  assert.deepEqual(shown[1]!.options.original, { label: "main", text: "old\n", language: "plaintext" });
  assert.equal((shown[1]!.options as { staged?: string }).staged, "mid\n");
});

test("a request with another base switches the open diff, and one without keeps its base", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  await backend("one", {
    groups: [group("unstaged", "Unstaged", [FILE])],
    files: [{ file: FILE, status: "modified" }],
    baseline: () => ({ text: "old\n", staged: "mid\n" }),
  });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  await host.run("vcs.showFileChanges", { window, arguments: { ...showArguments("unstaged", FILE), base: "index" } });
  assert.equal(shown.length, 1);
  assert.deepEqual([shown[0]!.original, shown[0]!.label, shown[0]!.staged], ["mid\n", "Staged", "mid\n"]);
  assert.equal((shown[0]!.actions!.at(-1) as { toggled?: boolean }).toggled, true);
  // Opened again without a base, it stays on Staged, and the setting is untouched.
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  assert.equal(shown[0]!.label, "Staged");
  assert.equal(await settings.get("vcs.diff.base"), "head");
  // A refresh keeps the base.
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await settle();
  assert.equal(shown[0]!.original, "mid\n");
});

test("Compare with Staged switches the open tab between the bases without writing the setting", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.addDocument({ uri: FILE, text: "new\n" });
  await backend("one", {
    groups: [group("unstaged", "Unstaged", [FILE])],
    files: [{ file: FILE, status: "modified" }],
    baseline: () => ({ text: "old\n", staged: "mid\n" }),
  });
  await host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", FILE) });
  const toggle = { backend: "one", repository: ROOT, file: FILE };
  await host.run("vcs.toggleDiffBase", { window, arguments: toggle });
  assert.deepEqual([shown[0]!.original, shown[0]!.label, shown[0]!.closed], ["mid\n", "Staged", false]);
  await host.run("vcs.toggleDiffBase", { window, arguments: toggle });
  assert.deepEqual([shown[0]!.original, shown[0]!.label, shown[0]!.staged], ["old\n", "main", "mid\n"]);
  assert.equal(await settings.get("vcs.diff.base"), "head");
});

const TREE_FILES = ["z.txt", "src/b/deep.rs", "src/a.rs", "src/b2/x10.rs", "src/b2/x9.rs", "Alpha.txt"].map((name) => `${ROOT}/${name}`);

test("the order of a group's files is the one its rows show in either layout, without folders listed as one entry", async () => {
  const unstaged = group("unstaged", "Unstaged", [...TREE_FILES, `${ROOT}/vendor/`]);
  const names = (layout: "list" | "tree") => fileOrder(REPOSITORY, unstaged, layout).map((uri) => uri.slice(ROOT.length + 1));
  const walk = async (base: string): Promise<string[]> => {
    const files: string[] = [];
    for (const row of await folderChildren(REPOSITORY, unstaged, base, true)) {
      if (row.resource!.kind === "folder") files.push(...(await walk(row.resource!.uri)));
      else files.push(row.resource!.uri);
    }
    return files;
  };
  assert.deepEqual(names("tree"), ["src/b/deep.rs", "src/b2/x9.rs", "src/b2/x10.rs", "src/a.rs", "Alpha.txt", "z.txt"]);
  assert.deepEqual(names("tree"), (await walk(ROOT)).map((uri) => uri.slice(ROOT.length + 1)));
  assert.deepEqual(names("list"), ["Alpha.txt", "src/a.rs", "src/b/deep.rs", "src/b2/x9.rs", "src/b2/x10.rs", "z.txt"]);
  assert.deepEqual(
    fileOrder(REPOSITORY, unstaged, "list"),
    listChildren(REPOSITORY, unstaged).map((row) => row.resource!.uri).filter((uri) => !uri.endsWith("/")),
  );
});

/** A repository whose Unstaged group has `names`, all modified with a baseline unless `binary`. */
async function reviewing(names: string[], binary: string[] = []) {
  const window = host.openWindow({ roots: [ROOT] });
  const files = names.map((name) => `${ROOT}/${name}`);
  for (const uri of files) host.addDocument({ uri, text: "new\n" });
  const answers: Answers = {
    groups: [group("staged", "Staged", []), group("unstaged", "Unstaged", files)],
    files: files.map((file) => ({ file, status: "modified" })),
    baseline: (file) => (binary.some((name) => file === `${ROOT}/${name}`) ? null : { text: "old\n" }),
  };
  await backend("one", answers);
  const show = (name: string) => host.run("vcs.showFileChanges", { window, arguments: showArguments("unstaged", `${ROOT}/${name}`) });
  /** Runs a step the last opened diff was given, or one from the file `name`. */
  const step = (direction: "previous" | "next", name: string) =>
    host.run("vcs.stepFileChanges", { window, arguments: { ...showArguments("unstaged", `${ROOT}/${name}`), direction } });
  const change = async () => {
    await (await vcs.client()).changed({ backend: "one", repository: ROOT });
    await settle();
  };
  return { window, answers, show, step, change };
}

/** The files a diff steps to. */
const around = ({ steps }: Shown) => (steps === null ? null : [steps.previous?.label, steps.next?.label]);

test("a diff opened from a row steps to the files around it, and stops at the ends of its group", async () => {
  const { show, answers } = await reviewing(["a.txt", "b.txt", "c.txt"]);
  answers.groups = [group("staged", "Staged", [`${ROOT}/d.txt`]), answers.groups[1]!];
  await show("b.txt");
  await show("a.txt");
  await show("c.txt");
  assert.deepEqual(shown.map(around), [["a.txt", "c.txt"], [undefined, "b.txt"], ["b.txt", undefined]]);
  assert.equal(shown[0]!.steps!.next!.command, "vcs.stepFileChanges");
  assert.deepEqual(shown[0]!.steps!.next!.arguments, { ...showArguments("unstaged", `${ROOT}/b.txt`), direction: "next" });
});

test("a step opens a focused preview at the first or last hunk and selects its row", async () => {
  const { step, show } = await reviewing(["a.txt", "b.txt", "c.txt"]);
  await show("a.txt");
  await step("next", "a.txt");
  assert.deepEqual([shown[1]!.options.preview, shown[1]!.options.focus, shown[1]!.options.start], [true, undefined, "firstHunk"]);
  assert.deepEqual(around(shown[1]!), ["a.txt", "c.txt"]);
  const row = (name: string) => [idOf(["group", "one", ROOT, "unstaged"]), idOf(["file", "one", ROOT, "unstaged", `${ROOT}/${name}`])];
  assert.deepEqual(host.view(VIEW).reveals, [row("b.txt")]);
  // The first file's own tab is shown again, still a regular one.
  await step("previous", "b.txt");
  assert.equal(shown.length, 2);
  assert.deepEqual([shown[0]!.activations, shown[0]!.starts], [[undefined], ["lastHunk"]]);
  assert.deepEqual(host.view(VIEW).reveals.at(-1), row("a.txt"));
});

test("the row is selected through its joined folders, and through its repository when there are several", async () => {
  const { step } = await reviewing(["a.txt", "src/main/b.txt"]);
  await treeLayout();
  await settle();
  await step("previous", "a.txt");
  const path = [
    idOf(["group", "one", ROOT, "unstaged"]),
    idOf(["folder", "one", ROOT, "unstaged", `${ROOT}/src/main`]),
    idOf(["file", "one", ROOT, "unstaged", `${ROOT}/src/main/b.txt`]),
  ];
  assert.deepEqual(host.view(VIEW).reveals, [path]);

  const window = host.openWindow({ roots: [ROOT, "file:///other"] });
  await backend("two", { groups: [] }, "file:///other");
  await host.run("vcs.stepFileChanges", { window, arguments: { ...showArguments("unstaged", `${ROOT}/a.txt`), direction: "previous" } });
  assert.deepEqual(host.view(VIEW).reveals.at(-1), [HEADER, ...path]);
});

test("a file staged out of its group keeps its place in it", async () => {
  const { answers, show, step, change } = await reviewing(["a.txt", "b.txt", "c.txt"]);
  await show("b.txt");
  answers.groups = [group("staged", "Staged", [`${ROOT}/b.txt`]), group("unstaged", "Unstaged", [`${ROOT}/a.txt`, `${ROOT}/c.txt`])];
  await change();
  assert.deepEqual(around(shown[0]!), ["a.txt", "c.txt"]);
  await step("next", "b.txt");
  assert.equal(shown[1]!.options.modified.document !== undefined, true);
  assert.deepEqual(around(shown[1]!), ["a.txt", undefined]);
  // The rest of the group is staged too.
  answers.groups = [group("staged", "Staged", ["a.txt", "b.txt", "c.txt"].map((name) => `${ROOT}/${name}`))];
  await change();
  assert.deepEqual(around(shown[1]!), [undefined, undefined]);
});

test("a step skips files without a text diff, and says so where none is left", async () => {
  const { window, step } = await reviewing(["a.txt", "b.png", "c.txt", "d.png"], ["b.png", "d.png"]);
  await step("next", "a.txt");
  assert.deepEqual(shown.map(({ options }) => (options as { title?: string }).title), ["Diff: c.txt"]);
  await step("next", "c.txt");
  assert.equal(shown.length, 1);
  await step("previous", "a.txt");
  assert.deepEqual(host.shownMessages().map(({ text }) => text), ["Last difference in the last file", "First difference in the first file"]);
  assert.equal(await host.run("vcs.stepFileChanges", { window, arguments: showArguments("unstaged", FILE) }), "unavailable");
});

test("the latest way a diff was opened decides whether it steps", async () => {
  const { window, show } = await reviewing(["a.txt", "b.txt"]);
  await show("a.txt");
  assert.deepEqual(around(shown[0]!), [undefined, "b.txt"]);
  // Asked for outside a group, as Show Diff in an editor of the file does.
  await host.run("vcs.showFileChanges", { window, arguments: { backend: "one", repository: ROOT, file: `${ROOT}/a.txt` } });
  assert.equal(around(shown[0]!), null);
  await show("a.txt");
  assert.deepEqual([shown.length, around(shown[0]!)], [1, [undefined, "b.txt"]]);
});

test("a layout change reorders the steps of the open diffs", async () => {
  const { show } = await reviewing(["a.txt", "m.txt", "src/z.txt"]);
  await show("m.txt");
  assert.deepEqual(around(shown[0]!), ["a.txt", "z.txt"]);
  await treeLayout();
  await settle();
  assert.deepEqual(around(shown[0]!), ["a.txt", undefined]);
});

test("the stage key runs an action without `multiple` on each selected file", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  const files = [`${ROOT}/a.txt`, `${ROOT}/b.txt`];
  const staged: unknown[] = [];
  await commands.register("git.stage", ({ arguments: args }) => void staged.push(args));
  await backend("one", { groups: [group("unstaged", "Unstaged", files, [{ ...STAGE, role: "stage" }])] });
  await running();
  const ids = files.map((file) => idOf(["file", "one", ROOT, "unstaged", file]));
  await host.selectTreeItems(VIEW, window, ids);
  assert.equal(await host.run("vcs.stageFile", { window, view: VIEW }), "completed");
  assert.deepEqual(staged, files.map((path) => ({ repository: ROOT, group: "unstaged", path })));
});

test("the stage key runs the backend's action once on the selected rows that have it", async () => {
  const window = host.openWindow({ roots: [ROOT, "file:///other"] });
  const stage: GroupAction = { ...STAGE, role: "stage", multiple: true };
  const other = "file:///other";
  await backend("one", {
    groups: [group("staged", "Staged", [`${ROOT}/s.txt`]), group("unstaged", "Unstaged", [`${ROOT}/src/a.rs`], [stage]), group("untracked", "Untracked", [`${ROOT}/c.txt`], [stage])],
  });
  await backend("two", { groups: [group("unstaged", "Unstaged", [`${other}/x.txt`], [stage])] }, other);
  const given: unknown[] = [];
  await commands.register("git.stage", ({ arguments: args }) => void given.push(args));
  const press = async (...rows: Parameters<typeof idOf>[0][]) => {
    await host.selectTreeItems(VIEW, window, rows.map(idOf));
    return await host.run("vcs.stageFile", { window, view: VIEW });
  };
  await press(
    ["repository", "one", ROOT],
    ["file", "one", ROOT, "staged", `${ROOT}/s.txt`],
    ["folder", "one", ROOT, "unstaged", `${ROOT}/src`],
    ["group", "one", ROOT, "untracked"],
    ["file", "two", other, "unstaged", `${other}/x.txt`],
  );
  assert.deepEqual(given, [[
    { repository: ROOT, group: "unstaged", path: `${ROOT}/src` },
    { repository: ROOT, group: "untracked", path: ROOT },
    { repository: other, group: "unstaged", path: `${other}/x.txt` },
  ]]);
  assert.equal(await press(["file", "one", ROOT, "staged", `${ROOT}/s.txt`]), "unavailable");
});
