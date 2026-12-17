import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import type { TreeItem, WindowTarget } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { chainLister } from "../src/chains.js";
import { createState } from "../src/state.js";
import { ACTIVATE, JOIN_CHAIN, OPEN_FOLDER, parentPath, SPLIT_CHAIN, VIEW_ID, idPath, parseRowId, rowId } from "../src/rows.js";

const ROOT = "file:///work/app";
const OTHER = "file:///work/lib";

let window: WindowTarget;

async function children(parent: string | null = null, target: WindowTarget = window): Promise<TreeItem[]> {
  return host.treeItems(VIEW_ID, target, parent);
}

const labels = (items: readonly TreeItem[]) => items.map((item) => item.label);

beforeEach(async () => {
  host.reset();
  host.seedFile(`${ROOT}/src/main.ts`, "main");
  host.seedFile(`${ROOT}/src/a10.ts`, "a10");
  host.seedFile(`${ROOT}/src/a9.ts`, "a9");
  host.seedFile(`${ROOT}/src/B.ts`, "b");
  host.seedFile(`${ROOT}/docs/guide.md`, "guide");
  host.seedFile(`${ROOT}/README.md`, "readme");
  host.seedFile(`${OTHER}/lib.ts`, "lib");
  window = host.openWindow({ roots: [ROOT, OTHER] });
  await start();
});

test("every root of the window is a top-level row", async () => {
  const [app, lib] = await children();
  assert.deepEqual(labels([app!, lib!]), ["app", "lib"]);
  assert.equal(app?.collapsibleState, "expanded");
  assert.equal(app?.description, "/work");
  assert.equal(app?.tooltip, "/work/app");
  assert.deepEqual(app?.icon, { folder: "app" });
  assert.notEqual(app?.id, lib?.id);
});

test("a window without roots offers to open a folder", async () => {
  const bare = host.openWindow();
  const [row] = await children(null, bare);
  assert.equal(row?.label, "Open Folder…");
  assert.equal(row?.command, OPEN_FOLDER);
});

test("folders come first, then files, by name with numbers in natural order", async () => {
  const [app] = await children();
  assert.deepEqual(labels(await children(app!.id)), ["docs", "src", "README.md"]);
  const src = (await children(app!.id))[1]!;
  assert.deepEqual(labels(await children(src.id)), ["a9.ts", "a10.ts", "B.ts", "main.ts"]);
});

test("rows carry file and folder icons and the open command", async () => {
  const [app] = await children();
  const [docs, , readme] = await children(app!.id);
  assert.deepEqual(docs?.icon, { folder: "docs" });
  assert.equal(docs?.collapsibleState, "collapsed");
  assert.equal(docs?.command, undefined);
  assert.deepEqual(readme?.icon, { file: "README.md" });
  assert.equal(readme?.collapsibleState, "none");
  assert.equal(readme?.command, ACTIVATE);
  assert.deepEqual(readme?.arguments, { uri: `${ROOT}/README.md` });
  assert.equal(parseRowId(readme!.id).uri, `${ROOT}/README.md`);
});

test("ignored entries are dimmed, and the setting hides them", async () => {
  await (await import("knot")).settings.set("files.ignored", ["README.md"]);
  const [app] = await children();
  const readme = (await children(app!.id)).find((item) => item.label === "README.md");
  assert.equal(readme?.muted, true);
  await host.run("explorer.toggle-ignored");
  assert.ok(!labels(await children(app!.id)).includes("README.md"));
  assert.ok(host.view(VIEW_ID).invalidated.length > 0, "visible folders reload");
  await host.run("explorer.toggle-ignored");
  assert.ok(labels(await children(app!.id)).includes("README.md"));
});

test("the Compact Folders button follows the setting", async () => {
  const knot = await import("knot");
  const pressed = () => host.view(VIEW_ID).actions.find((action) => action.label === "Compact Folders")?.toggled;
  assert.equal(pressed(), true);
  await host.run("explorer.toggle-compact-folders");
  assert.equal(await knot.settings.get("explorer.compactFolders"), false);
  assert.equal(pressed(), false);
  await knot.settings.set("explorer.compactFolders", true);
  assert.equal(pressed(), true);
  assert.equal(host.view(VIEW_ID).actions.find((action) => action.label === "Compact Folders")?.menuOnly, true);
});

test("the options menu toggles auto-reveal, and the Reveal button shows only while it is off", async () => {
  const knot = await import("knot");
  const view = host.view(VIEW_ID);
  const toggled = () => view.actions.find((action) => action.label === "Auto-Reveal Active File");
  const buttons = () => view.actions.filter((action) => !action.menuOnly).map((action) => action.label);
  assert.equal(toggled()?.toggled, true);
  assert.equal(toggled()?.menuOnly, true);
  assert.deepEqual(buttons(), ["New File", "New Folder"]);
  await host.run("explorer.toggle-auto-reveal");
  assert.equal(await knot.settings.get("explorer.autoReveal"), false);
  assert.equal(toggled()?.toggled, false);
  assert.deepEqual(buttons(), ["New File", "New Folder", "Reveal in Explorer"]);
  assert.equal(view.actions.find((action) => action.label === "Reveal in Explorer")?.command, "explorer.reveal-active-file");
  await host.run("explorer.toggle-auto-reveal");
  assert.deepEqual(buttons(), ["New File", "New Folder"]);
});

test("each gesture opens its kind of tab", async () => {
  const uri = `${ROOT}/README.md`;
  const run = (gesture: string) =>
    host.run(ACTIVATE, { view: VIEW_ID, arguments: { gesture, arguments: { uri } } });
  for (const gesture of ["click", "doubleClick", "enter", "middleClick", "rightClick"]) {
    await run(gesture);
  }
  assert.deepEqual(host.opens().map((open) => open.options), [
    { target: host.windowTargets()[0], preview: true, focus: false },
    { target: host.windowTargets()[0] },
    { target: host.windowTargets()[0] },
    { target: host.windowTargets()[0], focus: false },
  ]);
});

test("a change reloads only the loaded folders that contain it", async () => {
  const [app] = await children();
  const src = (await children(app!.id))[1]!;
  await children(src.id);
  const view = host.view(VIEW_ID);
  view.invalidated.length = 0;

  host.seedFile(`${ROOT}/src/new.ts`, "new");
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(view.invalidated.map((call) => call.parent), [src.id]);

  view.invalidated.length = 0;
  host.seedFile(`${ROOT}/docs/more.md`, "more");
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(view.invalidated.length, 0, "docs was never loaded");

  view.invalidated.length = 0;
  host.seedFile(`${ROOT}/top.txt`, "top");
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(view.invalidated.map((call) => call.parent), [app!.id]);
});

test("a batch naming the root reloads every loaded folder of it", async () => {
  const [app, lib] = await children();
  const src = (await children(app!.id))[1]!;
  await children(src.id);
  await children(lib!.id);
  const view = host.view(VIEW_ID);
  view.invalidated.length = 0;
  host.notifyWatchers(ROOT, [ROOT]);
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(view.invalidated.map((call) => call.parent).sort(), [app!.id, src.id].sort());
});

test("roots are followed once and dropped when no window shows them", async () => {
  assert.deepEqual(host.indexFeedRoots().sort(), [ROOT, OTHER]);
  host.setRoots(window, [ROOT]);
  await host.emit({ type: "workspaceChanged", workspace: { window, roots: [], generation: 1 } });
  assert.deepEqual(host.indexFeedRoots(), [ROOT]);
  const second = host.openWindow({ roots: [ROOT] });
  await host.emit({ type: "windowOpened", window: { target: second } as never });
  assert.deepEqual(host.indexFeedRoots(), [ROOT]);
});

test("a changed workspace reloads the root rows of that window", async () => {
  const view = host.view(VIEW_ID);
  view.invalidated.length = 0;
  host.setRoots(window, [OTHER]);
  await host.emit({ type: "workspaceChanged", workspace: { window, roots: [], generation: 1 } });
  assert.deepEqual(view.invalidated, [{ parent: null, window }]);
});

test("the active editor file is revealed when it changes, unless autoReveal is off", async () => {
  const id = host.addDocument({ uri: `${ROOT}/src/main.ts`, text: "main" });
  host.present(window, id);
  const target = host.tabTarget(window, 0);
  const view = host.view(VIEW_ID);
  await host.emit({ type: "activeTargetChanged", activeWindow: window, activeTarget: target });
  const [app] = await children();
  assert.deepEqual(view.reveals.at(-1), [
    app!.id,
    rowId(parseRowId(app!.id).root, `${ROOT}/src`),
    rowId(parseRowId(app!.id).root, `${ROOT}/src/main.ts`),
  ]);

  await (await import("knot")).settings.set("explorer.autoReveal", false);
  const before = view.reveals.length;
  await host.emit({ type: "activeTargetChanged", activeWindow: window, activeTarget: target });
  assert.equal(view.reveals.length, before);
});

test("a document that moves to another file is revealed at its new file", async () => {
  const id = host.addDocument({ uri: `${ROOT}/src/main.ts`, text: "main" });
  host.present(window, id);
  const info = async () => (await (await import("knot")).documents.get(id))!;
  const view = host.view(VIEW_ID);
  const before = view.reveals.length;
  await host.emit({ type: "documentChanged", document: await info() });
  assert.equal(view.reveals.length, before);

  host.document(id).resourceUri = `${ROOT}/src/renamed.ts`;
  const [app0] = await children();
  view.invalidated.length = 0;
  await host.emit({ type: "documentMoved", document: await info(), from: `${ROOT}/src/main.ts` });
  const [app] = await children();
  assert.equal(app!.id, app0!.id);
  // The folder reloads so the tree has the new file to select.
  assert.deepEqual(view.invalidated.map((call) => call.parent), [rowId(parseRowId(app!.id).root, `${ROOT}/src`)]);
  assert.deepEqual(view.reveals.at(-1), [
    app!.id,
    rowId(parseRowId(app!.id).root, `${ROOT}/src`),
    rowId(parseRowId(app!.id).root, `${ROOT}/src/renamed.ts`),
  ]);
});

test("Reveal Active File reveals the focused editor's file and focuses the explorer", async () => {
  const id = host.addDocument({ uri: `${OTHER}/lib.ts`, text: "lib" });
  host.present(window, id);
  await host.run("explorer.reveal-active-file");
  const [, lib] = await children();
  const root = parseRowId(lib!.id).root;
  assert.deepEqual(host.view(VIEW_ID).reveals.at(-1), [lib!.id, rowId(root, `${OTHER}/lib.ts`)]);
});

test("a file outside every root is not revealed", async () => {
  const id = host.addDocument({ uri: "file:///elsewhere/x.ts", text: "x" });
  host.present(window, id);
  await host.run("explorer.reveal-active-file");
  assert.equal(host.view(VIEW_ID).reveals.length, 0);
});

test("Reveal Active File on an untitled document is unavailable", async () => {
  const id = host.addDocument({ text: "unsaved" });
  host.present(window, id);
  assert.equal(await host.run("explorer.reveal-active-file"), "unavailable");
});

test("Toggle Explorer toggles the view", async () => {
  const view = host.view(VIEW_ID);
  const shown = view.visible;
  await host.run("explorer.toggle");
  assert.equal(view.visible, !shown);
});

const JAVA = `${ROOT}/lib/main/java`;

async function seedChain() {
  host.seedFile(`${JAVA}/App.java`, "app");
  host.seedFile(`${JAVA}/Util.java`, "util");
}

async function libRow() {
  const [app] = await children();
  return { app: app!, lib: (await children(app!.id)).find((item) => (item.label as string).startsWith("lib"))! };
}

test("a chain of folders that each hold only one folder is one row for the deepest", async () => {
  await seedChain();
  const { app, lib } = await libRow();
  const root = parseRowId(app.id).root;
  assert.equal(lib.label, "lib/main/java");
  assert.equal(lib.id, rowId(root, JAVA));
  assert.deepEqual(lib.resource, { uri: JAVA, kind: "folder" });
  assert.deepEqual(lib.icon, { folder: "lib" });
  assert.deepEqual(lib.actions?.find((action) => action.command === "file.copy-path")?.arguments, { uri: JAVA });
  assert.deepEqual(labels(await children(lib.id)), ["App.java", "Util.java"]);
});

test("an ignored folder ends a chain", async () => {
  await seedChain();
  await (await import("knot")).settings.set("files.ignored", ["java"]);
  const { lib } = await libRow();
  assert.equal(lib.label, "lib/main");
  const [java] = await children(lib.id);
  assert.equal(java?.label, "java");
  assert.equal(java?.muted, true);
});

test("hidden entries don't count, and nothing joins with the setting off", async () => {
  await seedChain();
  host.seedFile(`${ROOT}/lib/main/notes.log`, "notes");
  const knot = await import("knot");
  await knot.settings.set("files.ignored", ["notes.log"]);
  assert.equal((await libRow()).lib.label, "lib/main");
  await knot.settings.set("explorer.showIgnored", false);
  assert.equal((await libRow()).lib.label, "lib/main/java");
  const view = host.view(VIEW_ID);
  view.invalidated.length = 0;
  await knot.settings.set("explorer.compactFolders", false);
  assert.ok(view.invalidated.length > 0, "loaded folders reload");
  assert.equal((await libRow()).lib.label, "lib");
});

test("reveal skips the folders that fold into a deeper row", async () => {
  await seedChain();
  const id = host.addDocument({ uri: `${JAVA}/App.java`, text: "app" });
  host.present(window, id);
  await host.run("explorer.reveal-active-file");
  const { app } = await libRow();
  const root = parseRowId(app.id).root;
  assert.deepEqual(host.view(VIEW_ID).reveals.at(-1), [app.id, rowId(root, JAVA), rowId(root, `${JAVA}/App.java`)]);
});

test("a folder inside a chain resolves to the joined row", async () => {
  await seedChain();
  const { app } = await libRow();
  const root = (await (await import("knot")).workspaces.get(window))!.roots[0]!;
  const list = await chainLister(createState(), window);
  assert.deepEqual(await idPath(root, `${ROOT}/lib/main`, list), [app.id, rowId(root.id, JAVA)]);
  assert.deepEqual(await idPath(root, `${ROOT}/lib/main`, null), [
    app.id, rowId(root.id, `${ROOT}/lib`), rowId(root.id, `${ROOT}/lib/main`),
  ]);
});

test("a change that splits a chain reloads the row above it, and other changes inside don't", async () => {
  await seedChain();
  const { app, lib } = await libRow();
  await children(lib.id);
  const view = host.view(VIEW_ID);
  view.invalidated.length = 0;
  host.seedFile(`${JAVA}/More.java`, "more");
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(view.invalidated.map((call) => call.parent), [lib.id]);

  view.invalidated.length = 0;
  host.seedFile(`${ROOT}/lib/main/build.gradle`, "build");
  await new Promise((resolve) => setImmediate(resolve));
  assert.deepEqual(view.invalidated.map((call) => call.parent), [app.id]);
  assert.equal((await libRow()).lib.label, "lib/main");
});

test("the latest reveal wins over an earlier one still resolving its rows", async () => {
  await seedChain();
  const deep = host.addDocument({ uri: `${JAVA}/App.java`, text: "app" });
  const top = host.addDocument({ uri: `${ROOT}/README.md`, text: "readme" });
  host.present(window, deep);
  host.present(window, top);
  const view = host.view(VIEW_ID);
  await Promise.all([
    host.emit({ type: "activeTargetChanged", activeWindow: window, activeTarget: host.tabTarget(window, 0) }),
    host.emit({ type: "activeTargetChanged", activeWindow: window, activeTarget: host.tabTarget(window, 1) }),
  ]);
  assert.equal(view.reveals.at(-1)?.at(-1), rowId(parseRowId((await children())[0]!.id).root, `${ROOT}/README.md`));
});

const WEB = `${ROOT}/web/static/img`;

const menuArguments = (item: TreeItem, command: string) =>
  item.actions?.find((action) => action.command === command)?.arguments as Record<string, string> | undefined;

test("Show Folders Separately splits one chain, and Compact Folders joins it again", async () => {
  await seedChain();
  host.seedFile(`${WEB}/logo.png`, "logo");
  const { app, lib } = await libRow();
  const view = host.view(VIEW_ID);
  const rows = async () => labels((await children(app.id)).filter((item) => /^(lib|web)/.test(item.label as string)));
  assert.deepEqual(await rows(), ["lib/main/java", "web/static/img"]);
  assert.equal(menuArguments(lib, JOIN_CHAIN), undefined);

  const args = menuArguments(lib, SPLIT_CHAIN)!;
  assert.equal(args.id, lib.id);
  view.invalidated.length = 0;
  await host.run(SPLIT_CHAIN, { arguments: args });
  assert.deepEqual(view.invalidated.map((call) => call.parent), [app.id]);
  assert.deepEqual(await rows(), ["lib", "web/static/img"]);

  const split = (await children(app.id)).find((item) => item.label === "lib")!;
  assert.equal(menuArguments(split, SPLIT_CHAIN), undefined);
  assert.deepEqual(menuArguments(split, JOIN_CHAIN)?.folders, args.folders);
  const [main] = await children(split.id);
  assert.equal(main?.label, "main");
  assert.equal(menuArguments(main!, JOIN_CHAIN), undefined);
  const [java] = await children(main!.id);
  assert.equal(java?.label, "java");
  assert.deepEqual(labels(await children(java!.id)), ["App.java", "Util.java"]);

  await host.run(JOIN_CHAIN, { arguments: menuArguments(split, JOIN_CHAIN)! });
  assert.deepEqual(await rows(), ["lib/main/java", "web/static/img"]);
});

test("reveal goes through the rows of a split chain, and the setting resets the splits", async () => {
  await seedChain();
  const { app, lib } = await libRow();
  await host.run(SPLIT_CHAIN, { arguments: menuArguments(lib, SPLIT_CHAIN)! });
  const root = parseRowId(app.id).root;
  const id = host.addDocument({ uri: `${JAVA}/App.java`, text: "app" });
  host.present(window, id);
  await host.run("explorer.reveal-active-file");
  assert.deepEqual(host.view(VIEW_ID).reveals.at(-1), [
    app.id,
    rowId(root, `${ROOT}/lib`),
    rowId(root, `${ROOT}/lib/main`),
    rowId(root, JAVA),
    rowId(root, `${JAVA}/App.java`),
  ]);

  await host.run("explorer.toggle-compact-folders");
  await host.run("explorer.toggle-compact-folders");
  assert.equal((await libRow()).lib.label, "lib/main/java");
});

test("a root is described by its parent folder, with the home folder as a tilde", () => {
  const home = "file:///Users/me";
  assert.equal(parentPath("file:///Users/me/src/app", home), "~/src");
  assert.equal(parentPath("file:///Users/me/app", home), "~");
  assert.equal(parentPath("file:///Users/mem/app", home), "/Users/mem");
  assert.equal(parentPath("file:///work/app/", home), "/work");
  assert.equal(parentPath("file:///app", null), "/");
  assert.equal(parentPath("file:///Users/me/src/app", null), "/Users/me/src");
});
