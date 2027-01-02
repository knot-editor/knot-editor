import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import type { WindowTarget } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import {
  COPY, CUT, DELETE, DELETE_NOW, DROP, DROP_FILES, NEW_FILE, NEW_FOLDER, OPEN_FOLDER, PASTE, RENAME, REVEAL_ACTIVE, VIEW_ID, parseRowId, rowId,
} from "../src/rows.js";
import { copyName, pathSegments, renameSelection } from "../src/names.js";

const ROOT = "file:///work/app";

let window: WindowTarget;
let rootRow: string;
let rootId: string;

async function rows(parent: string | null = null) {
  return host.treeItems(VIEW_ID, window, parent);
}

beforeEach(async () => {
  host.reset();
  host.seedFile(`${ROOT}/src/main.ts`, "main");
  host.seedFile(`${ROOT}/README.md`, "readme");
  window = host.openWindow({ roots: [ROOT] });
  await start();
  [rootRow] = (await rows()).map((item) => item.id) as [string];
  rootId = parseRowId(rootRow).root;
});

test("names split into path segments and refuse empty, absolute, and relative ones", () => {
  assert.deepEqual(pathSegments("a/b/c.txt"), { segments: ["a", "b", "c.txt"] });
  for (const bad of ["/a", "a//b", "a/", "a/../b", "."]) assert.ok("problem" in pathSegments(bad), bad);
  assert.deepEqual(renameSelection("main.test.ts", false), [0, 9]);
  assert.deepEqual(renameSelection("main.ts", true), [0, 7]);
  assert.deepEqual(renameSelection(".gitignore", false), [0, 10]);
});

test("rows offer new items in folders and rename and delete below the roots", async () => {
  const [src, readme] = await rows(rootRow);
  const commands = (item: typeof src) => item?.actions?.map((action) => action.command);
  assert.deepEqual(commands((await rows())[0]), [NEW_FILE, NEW_FOLDER, PASTE]);
  assert.deepEqual(commands(src), [NEW_FILE, NEW_FOLDER, CUT, COPY, PASTE, RENAME, DELETE]);
  assert.deepEqual(commands(readme), [CUT, COPY, PASTE, RENAME, DELETE]);
  assert.ok(src?.actions?.every((action) => action.menuOnly === true));
  assert.deepEqual(src?.actions?.[0]?.arguments, { id: src?.id });
});

test("New File validates names, creates missing folders, opens a tab, and reloads the parent", async () => {
  host.answer("editNewItem", { kind: "accepted", value: "docs/guide.md", highlighted: null });
  host.type("README.md", "docs/guide.md", "/x");
  await host.run(NEW_FILE, { arguments: { id: rootRow } });
  const [prompt] = host.prompts().filter((entry) => entry.kind === "editNewItem");
  assert.equal((prompt?.options as { id: string }).id, rootRow);
  assert.deepEqual(host.inputMessages(), [null, "README.md already exists here", null, "A name cannot start with a slash"]);
  assert.equal(await (await import("knot")).files.stat(`${ROOT}/docs/guide.md`) !== null, true);
  assert.deepEqual(host.opens().map((open) => open.uri), [`${ROOT}/docs/guide.md`]);
  assert.ok(host.view(VIEW_ID).invalidated.some((call) => call.parent === rootRow));
  assert.equal(host.view(VIEW_ID).reveals.at(-1)?.at(-1), rowId(rootId, `${ROOT}/docs/guide.md`));
});

test("New Folder creates a folder without opening anything, and a dismissed edit changes nothing", async () => {
  host.answer("editNewItem", { kind: "accepted", value: "assets", highlighted: null });
  await host.run(NEW_FOLDER, { arguments: { id: rootRow } });
  assert.equal((await (await import("knot")).files.stat(`${ROOT}/assets`))?.kind, "directory");
  assert.equal(host.opens().length, 0);

  host.answer("editNewItem", { kind: "dismissed" });
  await host.run(NEW_FILE, { arguments: { id: rootRow } });
  assert.equal(await (await import("knot")).files.stat(`${ROOT}/dismissed`), null);
});

test("Rename moves the entry and refuses names that exist", async () => {
  const readme = (await rows(rootRow)).find((item) => item.label === "README.md")!;
  host.answer("editLabel", { kind: "accepted", value: "NOTES.md", highlighted: null });
  host.type("src", "a/b", "");
  await host.run(RENAME, { arguments: { id: readme.id } });
  const [prompt] = host.prompts().filter((entry) => entry.kind === "editLabel");
  assert.deepEqual((prompt?.options as { selection: number[] }).selection, [0, 6]);
  assert.deepEqual(host.inputMessages(), [null, "src already exists here", "A name cannot contain a slash", "A name must be provided"]);
  const api = await import("knot");
  assert.equal(await api.files.stat(`${ROOT}/README.md`), null);
  assert.equal((await api.files.stat(`${ROOT}/NOTES.md`))?.kind, "file");
});

test("Delete asks first and moves the entry away only when confirmed", async () => {
  const readme = (await rows(rootRow)).find((item) => item.label === "README.md")!;
  const api = await import("knot");
  host.answer("showConfirmation", { kind: "dismissed" });
  await host.run(DELETE, { arguments: [{ id: readme.id }] });
  assert.equal((await api.files.stat(`${ROOT}/README.md`))?.kind, "file");
  host.answer("showConfirmation", { kind: "confirmed" });
  await host.run(DELETE, { arguments: [{ id: readme.id }] });
  assert.equal(await api.files.stat(`${ROOT}/README.md`), null);
  assert.ok(host.view(VIEW_ID).invalidated.some((call) => call.parent === rootRow));
});

test("a command in the view takes the selected row, and those for one row are unavailable with several", async () => {
  const [src, readme] = await rows(rootRow);
  const api = await import("knot");
  host.answer("showConfirmation", { kind: "confirmed" });
  await host.run(COPY, { arguments: [{ id: readme!.id }] });
  await host.selectTreeItems(VIEW_ID, window, [src!.id, readme!.id]);
  for (const command of [RENAME, PASTE, NEW_FILE, NEW_FOLDER]) {
    assert.equal(await host.run(command, { view: VIEW_ID }), "unavailable", command);
  }
  await host.selectTreeItems(VIEW_ID, window, [readme!.id]);
  assert.equal(await host.run(DELETE, { view: VIEW_ID }), "completed");
  assert.equal(await api.files.stat(`${ROOT}/README.md`), null);
  assert.equal((await api.files.stat(`${ROOT}/src`))?.kind, "directory");
});

/** The ID of the row of `path`, relative to the root. */
const at = (path: string) => rowId(rootId, `${ROOT}/${path}`);

const exists = async (path: string) => (await (await import("knot")).files.stat(`${ROOT}/${path}`)) !== null;

const messages = () => host.notices().map((notice) => notice.message);

test("only cut, copy, and delete are offered for several rows", async () => {
  const [src] = await rows(rootRow);
  const multiple = src?.actions?.filter((action) => action.multiple).map((action) => action.command);
  assert.deepEqual(multiple, [CUT, COPY, DELETE]);
});

test("Delete asks once for several rows, counting a folder and what is in it as one", async () => {
  host.seedFile(`${ROOT}/a.txt`, "a");
  host.answer("showConfirmation", { kind: "confirmed" });
  await host.selectTreeItems(VIEW_ID, window, [at("src"), at("src/main.ts"), at("README.md")]);
  assert.equal(await host.run(DELETE, { view: VIEW_ID }), "completed");
  const asked = host.prompts().filter((entry) => entry.kind === "showConfirmation");
  assert.deepEqual(asked.map((entry) => (entry.options as { title: string }).title), ["Delete 2 items?"]);
  assert.deepEqual([await exists("src"), await exists("README.md"), await exists("a.txt")], [false, false, true]);
  assert.deepEqual(messages(), []);
});

test("Delete reports an entry that fails or is gone and deletes the rest", async () => {
  host.seedFile(`${ROOT}/a.txt`, "a");
  host.failNext("files.delete", "ProviderFailure");
  await host.run(DELETE_NOW, { arguments: ["gone.txt", "README.md", "a.txt"].map((path) => ({ id: at(path) })) });
  assert.deepEqual(messages(), ["gone.txt no longer exists", "Cannot delete README.md: ProviderFailure"]);
  assert.deepEqual([await exists("README.md"), await exists("a.txt")], [true, false]);
});

test("a selection with a root is neither deleted, cut, nor copied", async () => {
  await host.selectTreeItems(VIEW_ID, window, [rootRow, at("README.md")]);
  for (const command of [DELETE, DELETE_NOW, CUT, COPY]) {
    assert.equal(await host.run(command, { view: VIEW_ID }), "unavailable", command);
  }
  assert.equal(await exists("README.md"), true);
});

test("Copy and Paste duplicate several rows in one folder, without nested ones", async () => {
  host.seedFile(`${ROOT}/docs/guide.md`, "guide");
  await host.selectTreeItems(VIEW_ID, window, [at("src"), at("src/main.ts"), at("README.md")]);
  await host.run(COPY, { view: VIEW_ID });
  await host.run(PASTE, { arguments: { id: at("docs") } });
  assert.deepEqual(
    [await exists("docs/src/main.ts"), await exists("docs/README.md"), await exists("docs/main.ts"), await exists("src/main.ts")],
    [true, true, false, true],
  );
  assert.equal(host.view(VIEW_ID).reveals.length, 1);
  assert.equal(host.view(VIEW_ID).reveals.at(-1)?.at(-1), at("docs/README.md"));
  // What was copied can be pasted again.
  await host.run(PASTE, { arguments: { id: at("docs") } });
  assert.equal(await exists("docs/README%20copy.md"), true);
});

test("a cut entry that cannot move is reported and stays cut, and the rest move", async () => {
  host.seedFile(`${ROOT}/a.txt`, "a");
  host.seedFile(`${ROOT}/b.txt`, "b");
  host.seedFile(`${ROOT}/src/README.md`, "other");
  await host.selectTreeItems(VIEW_ID, window, ["README.md", "a.txt", "b.txt"].map(at));
  await host.run(CUT, { view: VIEW_ID });
  await host.run(DELETE_NOW, { arguments: [{ id: at("b.txt") }] });
  await host.run(PASTE, { arguments: { id: at("src") } });
  assert.deepEqual(messages(), ["README.md already exists in the destination", "b.txt no longer exists"]);
  assert.deepEqual([await exists("README.md"), await exists("src/a.txt")], [true, true]);

  host.seedFile(`${ROOT}/docs/guide.md`, "guide");
  await host.run(PASTE, { arguments: { id: at("docs") } });
  assert.deepEqual([await exists("README.md"), await exists("docs/README.md")], [false, true]);
  assert.equal(messages().length, 2);
  assert.equal(await host.run(PASTE, { arguments: { id: at("docs") } }), "unavailable");
});

test("Enter on several rows opens the files among them", async () => {
  const command = host.view(VIEW_ID).contribution.openSelection!;
  host.failNext("documents.open", "ResourceNotFound");
  const row = (path: string) => ({ uri: `${ROOT}/${path}` });
  await host.run(command, { view: VIEW_ID, arguments: [null, row("gone.txt"), row("src/main.ts"), row("README.md")] });
  assert.deepEqual(host.opens().map((open) => open.uri), [`${ROOT}/src/main.ts`, `${ROOT}/README.md`]);
  assert.deepEqual(messages(), ["Cannot open gone.txt: ResourceNotFound"]);
});

test("a command on several rows of another tree does not fall back to the active file", async () => {
  const api = await import("knot");
  host.present(window, host.addDocument({ uri: `${ROOT}/README.md` }));
  host.answer("showConfirmation", { kind: "confirmed" });
  const resources = ["src/main.ts", "README.md"].map((path) => ({ uri: `${ROOT}/${path}`, kind: "file" as const }));
  await host.selectTreeItems(VIEW_ID, window, ["a", "b"], null, resources);
  assert.equal(await host.run(DELETE, { view: "other.tree" }), "unavailable");
  assert.equal((await api.files.stat(`${ROOT}/README.md`))?.kind, "file");
});

test("a root is neither renamed nor deleted, and F2 and Delete are bound in the view", async () => {
  assert.equal(await host.run(RENAME, { arguments: { id: rootRow } }), "unavailable");
  assert.equal(await host.run(DELETE, { arguments: [{ id: rootRow }] }), "unavailable");
  const bound = host.bindings().filter((binding) => binding.view === VIEW_ID).map((binding) => [binding.key, binding.command]);
  assert.ok(bound.some(([key, command]) => key === "f2" && command === RENAME));
  assert.ok(bound.some(([key, command]) => key === "delete" && command === DELETE));
  assert.ok(bound.some(([key, command]) => key === "cmd-backspace" && command === DELETE));
});

test("Copy then Paste duplicates a file, picking name copy when the name is taken", async () => {
  const api = await import("knot");
  const readme = (await rows(rootRow)).find((item) => item.label === "README.md")!;
  const src = (await rows(rootRow)).find((item) => item.label === "src")!;
  assert.equal(await host.run(PASTE, { arguments: { id: rootRow } }), "unavailable");

  await host.run(COPY, { arguments: [{ id: readme.id }] });
  await host.run(PASTE, { arguments: { id: src.id } });
  assert.equal(await api.files.readText(`${ROOT}/src/README.md`), "readme");
  await host.run(PASTE, { arguments: { id: rootRow } });
  await host.run(PASTE, { arguments: { id: readme.id } });
  assert.equal(await api.files.readText(`${ROOT}/README%20copy.md`), "readme");
  assert.equal(await api.files.readText(`${ROOT}/README%20copy%202.md`), "readme");
  assert.equal(await api.files.readText(`${ROOT}/README.md`), "readme");
  assert.ok(host.view(VIEW_ID).invalidated.some((call) => call.parent === rootRow));
});

test("Copy duplicates a folder, and Cut moves an entry once", async () => {
  const api = await import("knot");
  const src = (await rows(rootRow)).find((item) => item.label === "src")!;
  await host.run(COPY, { arguments: [{ id: src.id }] });
  await host.run(PASTE, { arguments: { id: rootRow } });
  assert.equal(await api.files.readText(`${ROOT}/src%20copy/main.ts`), "main");

  const readme = (await rows(rootRow)).find((item) => item.label === "README.md")!;
  await host.run(CUT, { arguments: [{ id: readme.id }] });
  await host.run(PASTE, { arguments: { id: src.id } });
  assert.equal(await api.files.stat(`${ROOT}/README.md`), null);
  assert.equal(await api.files.readText(`${ROOT}/src/README.md`), "readme");
  assert.equal(await host.run(PASTE, { arguments: { id: src.id } }), "unavailable");
});

test("Cut refuses a taken name, and a root can be neither cut nor copied", async () => {
  const api = await import("knot");
  host.seedFile(`${ROOT}/src/README.md`, "other");
  const readme = (await rows(rootRow)).find((item) => item.label === "README.md")!;
  const src = (await rows(rootRow)).find((item) => item.label === "src")!;
  await host.run(CUT, { arguments: [{ id: readme.id }] });
  await host.run(PASTE, { arguments: { id: src.id } });
  assert.equal(await api.files.readText(`${ROOT}/README.md`), "readme");
  assert.equal(await api.files.readText(`${ROOT}/src/README.md`), "other");
  assert.equal(await host.run(CUT, { arguments: [{ id: rootRow }] }), "unavailable");
  assert.equal(await host.run(COPY, { arguments: [{ id: rootRow }] }), "unavailable");
});

test("the resource menu reveals a file in the explorer anywhere but the explorer", () => {
  assert.deepEqual(host.menuItems("resource"), [
    { command: REVEAL_ACTIVE, when: ["resource:file", `!view:${VIEW_ID}`], group: "1_reveal", order: 1 },
  ]);
});

test("copies are named before the extension, and the clipboard keys are bound in the view", () => {
  assert.equal(copyName("a.test.ts", false, 1), "a.test copy.ts");
  assert.equal(copyName("a.ts", false, 3), "a copy 3.ts");
  assert.equal(copyName(".env", false, 1), ".env copy");
  assert.equal(copyName("v1.2", true, 2), "v1.2 copy 2");
  const bound = host.bindings().filter((binding) => binding.view === VIEW_ID).map((binding) => binding.key);
  for (const key of ["cmd-c", "cmd-x", "cmd-v"]) assert.ok(bound.includes(key), key);
});

function dropArguments(source: string | string[], target: string, copy = false) {
  const sources = [source].flat().map((id) => ({ id, arguments: null }));
  return { sources, target: { id: target, arguments: null }, copy };
}

test("rows declare drags: entries drag and take drops, roots only take drops", async () => {
  const [root] = await rows();
  assert.equal(root?.draggable, undefined);
  assert.equal(root?.dropTarget, true);
  for (const item of await rows(rootRow)) {
    const label = item.label as string;
    assert.equal(item.draggable, true, label);
    assert.equal(item.dropTarget, true, label);
    assert.equal(item.resource?.uri, `${ROOT}/${label}`, label);
  }
});

test("dropping moves a file and a folder, and a file target means its folder", async () => {
  const api = await import("knot");
  host.seedFile(`${ROOT}/lib/util.ts`, "util");
  const items = await rows(rootRow);
  const id = (label: string) => items.find((item) => item.label === label)!.id;
  await host.run(DROP, { arguments: dropArguments(id("README.md"), id("src")) });
  assert.equal(await api.files.stat(`${ROOT}/README.md`), null);
  assert.equal(await api.files.readText(`${ROOT}/src/README.md`), "readme");
  assert.ok(host.view(VIEW_ID).invalidated.some((call) => call.parent === rootRow));

  const main = rowId(rootId, `${ROOT}/src/main.ts`);
  await host.run(DROP, { arguments: dropArguments(id("lib"), main) });
  assert.equal(await api.files.readText(`${ROOT}/src/lib/util.ts`), "util");
  assert.equal(await api.files.stat(`${ROOT}/lib`), null);
});

test("dropping several rows moves or copies them all, a nested one with its folder", async () => {
  const api = await import("knot");
  host.seedFile(`${ROOT}/lib/util.ts`, "util");
  host.seedFile(`${ROOT}/notes.txt`, "notes");
  const row = (path: string) => rowId(rootId, `${ROOT}/${path}`);
  const dragged = [row("lib"), row("lib/util.ts"), row("notes.txt")];
  await host.run(DROP, { arguments: dropArguments(dragged, row("src"), true) });
  assert.equal(await api.files.readText(`${ROOT}/src/lib/util.ts`), "util");
  assert.equal(await api.files.readText(`${ROOT}/src/notes.txt`), "notes");
  assert.equal(await api.files.stat(`${ROOT}/src/util.ts`), null);
  assert.equal(await api.files.readText(`${ROOT}/notes.txt`), "notes");

  await api.files.createDirectory(`${ROOT}/other`);
  await host.run(DROP, { arguments: dropArguments(dragged, row("other")) });
  assert.equal(await api.files.readText(`${ROOT}/other/lib/util.ts`), "util");
  assert.equal(await api.files.readText(`${ROOT}/other/notes.txt`), "notes");
  assert.equal(await api.files.stat(`${ROOT}/lib`), null);
  assert.equal(await api.files.stat(`${ROOT}/notes.txt`), null);
  assert.deepEqual(host.notices(), []);
});

test("Option-dropping copies with a free name, and a same-folder move does nothing", async () => {
  const api = await import("knot");
  const readme = (await rows(rootRow)).find((item) => item.label === "README.md")!;
  await host.run(DROP, { arguments: dropArguments(readme.id, rootRow, true) });
  assert.equal(await api.files.readText(`${ROOT}/README%20copy.md`), "readme");
  await host.run(DROP, { arguments: dropArguments(readme.id, rootRow) });
  assert.equal(await api.files.readText(`${ROOT}/README.md`), "readme");
});

test("dropping onto a taken name or into a folder's own descendant is refused", async () => {
  const api = await import("knot");
  host.seedFile(`${ROOT}/src/README.md`, "other");
  host.seedFile(`${ROOT}/src/deep/x.ts`, "x");
  const items = await rows(rootRow);
  const id = (label: string) => items.find((item) => item.label === label)!.id;
  await host.run(DROP, { arguments: dropArguments(id("README.md"), id("src")) });
  assert.equal(await api.files.readText(`${ROOT}/README.md`), "readme");
  assert.equal(await api.files.readText(`${ROOT}/src/README.md`), "other");

  const deep = rowId(rootId, `${ROOT}/src/deep`);
  await host.run(DROP, { arguments: dropArguments(id("src"), deep) });
  await host.run(DROP, { arguments: dropArguments(id("src"), id("src"), true) });
  assert.equal(await api.files.readText(`${ROOT}/src/deep/x.ts`), "x");
  assert.equal(await api.files.stat(`${ROOT}/src/deep/src`), null);
});

function dropFilesOn(target: string, ...files: string[]) {
  return host.run(DROP_FILES, { arguments: { files, target: { id: target, arguments: null } } });
}

test("files from another application are copied into a folder, or beside a file", async () => {
  const api = await import("knot");
  host.seedFile("file:///downloads/a.txt", "a");
  host.seedFile("file:///downloads/b.txt", "b");
  host.seedFile("file:///downloads/photos/cat.txt", "cat");
  const src = rowId(rootId, `${ROOT}/src`);
  await dropFilesOn(src, "file:///downloads/a.txt", "file:///downloads/photos");
  assert.equal(await api.files.readText(`${ROOT}/src/a.txt`), "a");
  assert.equal(await api.files.readText(`${ROOT}/src/photos/cat.txt`), "cat");
  assert.equal(await api.files.readText("file:///downloads/a.txt"), "a");
  assert.ok(host.view(VIEW_ID).invalidated.some((call) => call.parent === src));

  await dropFilesOn(rowId(rootId, `${ROOT}/src/main.ts`), "file:///downloads/b.txt");
  assert.equal(await api.files.readText(`${ROOT}/src/b.txt`), "b");
  assert.deepEqual(host.notices(), []);
});

test("a dropped file whose name is taken becomes a copy", async () => {
  const api = await import("knot");
  host.seedFile("file:///downloads/README.md", "other");
  await dropFilesOn(rootRow, "file:///downloads/README.md");
  assert.equal(await api.files.readText(`${ROOT}/README.md`), "readme");
  assert.equal(await api.files.readText(`${ROOT}/README%20copy.md`), "other");
});

test("a dropped file that cannot be copied is reported and the rest continue", async () => {
  const api = await import("knot");
  host.seedFile("file:///downloads/a.txt", "a");
  const src = rowId(rootId, `${ROOT}/src`);
  await dropFilesOn(src, "file:///downloads/gone.txt", `${ROOT}/src`, "file:///downloads/a.txt");
  assert.deepEqual(
    host.notices().map((notice) => notice.message),
    ["gone.txt no longer exists", "Cannot put src into itself"],
  );
  assert.equal(await api.files.stat(`${ROOT}/src/src`), null);
  assert.equal(await api.files.readText(`${ROOT}/src/a.txt`), "a");
});

const FRESH = "file:///work/fresh";

/** The projects package defines this key at startup in production. */
async function defineNewWindowSetting() {
  const api = await import("knot");
  await api.settings.define({
    key: "projects.openInNewWindow",
    type: "boolean",
    default: true,
    description: "Open projects and folders in a new window instead of replacing the current window.",
  });
}

async function openFolder(target: WindowTarget) {
  host.answer("pickFolder", { kind: "selected", uri: FRESH });
  await host.run(OPEN_FOLDER, { window: target });
}

test("Open Folder opens a new window from a rooted window by default", async () => {
  await defineNewWindowSetting();
  await openFolder(window);
  assert.deepEqual(host.rootsOf(window), [ROOT]);
  assert.deepEqual(host.windowTargets().map(host.rootsOf).sort(), [[ROOT], [FRESH]]);
});

test("Open Folder reuses a rootless window by default", async () => {
  await defineNewWindowSetting();
  const bare = host.openWindow();
  await openFolder(bare);
  assert.deepEqual(host.rootsOf(bare), [FRESH]);
  assert.deepEqual(host.windowTargets().map(host.rootsOf).sort(), [[ROOT], [FRESH]]);
});

test("Open Folder replaces in place with the setting off", async () => {
  await defineNewWindowSetting();
  const api = await import("knot");
  await api.settings.set("projects.openInNewWindow", false);
  await openFolder(window);
  assert.deepEqual(host.windowTargets(), [window]);
  assert.deepEqual(host.rootsOf(window), [FRESH]);
});

test("a filesystem root creates and renames entries, and reloads its row", async () => {
  const api = await import("knot");
  host.seedFile("file:///a.txt", "a");
  const top = host.openWindow({ roots: ["file:///"] });
  const [root] = await host.treeItems(VIEW_ID, top);
  assert.equal(root?.label, "/");
  assert.equal(root?.description, "/");
  const reloaded = () => host.view(VIEW_ID).invalidated.filter((call) => call.parent === root!.id).length;
  const ids = async () => (await host.treeItems(VIEW_ID, top, root!.id)).map((item) => parseRowId(item.id).uri);
  assert.ok((await ids()).includes("file:///a.txt"));

  host.answer("editNewItem", { kind: "accepted", value: "b.txt", highlighted: null });
  await host.run(NEW_FILE, { window: top, arguments: { id: root!.id } });
  assert.equal((await api.files.stat("file:///b.txt"))?.kind, "file");
  assert.equal(reloaded(), 1);

  const row = rowId(parseRowId(root!.id).root, "file:///b.txt");
  assert.deepEqual(host.view(VIEW_ID).reveals.at(-1), [root!.id, row]);
  host.answer("editLabel", { kind: "accepted", value: "c d.txt", highlighted: null });
  await host.run(RENAME, { window: top, arguments: { id: row } });
  assert.ok((await ids()).includes("file:///c%20d.txt"));
  assert.ok(!(await ids()).includes("file:///b.txt"));
  assert.equal(reloaded(), 2);
});
