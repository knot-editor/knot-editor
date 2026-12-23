import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, documents, history, windows } from "knot";
import type { DocumentSymbol, SymbolKind } from "knot";
import * as host from "knot/testing";
import { workspace } from "../src/contract.js";
import { COMMAND, GO_TO_BUFFER_COMMAND, GO_TO_LINE_COMMAND, GO_TO_SYMBOL_COMMAND, SEARCH_EVERYWHERE_COMMAND, SEARCH_ICON, start } from "../src/extension.js";

const ROOT = "file:///work/app";

beforeEach(async () => {
  host.reset();
  host.seedFile(`${ROOT}/src/main.ts`, "main");
  host.seedFile(`${ROOT}/src/ui/button.ts`, "button");
  host.seedFile(`${ROOT}/README.md`, "readme");
  host.openWindow({ roots: [ROOT] });
  await start();
});

test("each query lists the matching files with name and directory", async () => {
  host.query("butt");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(COMMAND);

  const [shown] = host.prompts();
  assert.equal((shown?.options as { initialTab: string }).initialTab, "files");
  const [all, matched] = host.pickerRows();
  assert.equal(all?.length, 3);
  assert.deepEqual(matched?.map((row) => [row.label, row.description]), [["button.ts", "src/ui"]]);
  assert.deepEqual(matched?.[0]?.labelMatches, [[0, 4]]);
  assert.deepEqual(matched?.[0]?.icon, { file: "button.ts" });
});

test("choosing a row opens that file", async () => {
  host.answer("showPicker", { kind: "selected", id: `file::${ROOT}/src/main.ts` });
  await host.run(COMMAND);

  assert.deepEqual(
    host.documentIds().map((id) => host.document(id).resourceUri),
    [`${ROOT}/src/main.ts`],
  );
});

test("dismissing opens nothing", async () => {
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(COMMAND);

  assert.equal(host.documentIds().length, 0);
});

test("a window without roots lists nothing", async () => {
  host.reset();
  host.openWindow();
  await start();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(COMMAND);

  assert.deepEqual(host.pickerRows(), [[]]);
});

test("several roots are ranked as one, each hit's root name starting its description", async () => {
  host.seedFile("file:///work/lib/util.ts", "util");
  host.seedFile("file:///work/lib/button.ts", "button");
  host.setRoots(host.windowTargets()[0]!, [ROOT, "file:///work/lib"]);
  host.query("butt");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(COMMAND);

  const [all, matched] = host.pickerRows();
  assert.deepEqual(all?.map((row) => row.description), ["app", "app/src", "app/src/ui", "lib", "lib"]);
  assert.deepEqual(matched?.map((row) => [row.label, row.description]), [
    ["button.ts", "app/src/ui"],
    ["button.ts", "lib"],
  ]);
});

test("a toolbar search button runs Go to File", async () => {
  const [window] = host.windowTargets();
  assert.deepEqual(
    host.toolbarItems(window!).map((item) => [item.id, item.text, item.icon, item.side, item.command?.name]),
    [["go-to-file", "", SEARCH_ICON, "right", COMMAND]],
  );
});

test("Search Everywhere asks for each tab and lists files and actions", async () => {
  await commands.register("demo.save", async () => {}, {
    title: "Save Everything",
    description: "Save all",
  });
  host.selectTab("files", "actions");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);

  const [shown] = host.prompts();
  const options = shown?.options as { title: string; tabs: { id: string; placeholder?: string }[] };
  assert.deepEqual(options.tabs.map((tab) => tab.id), ["all", "buffers", "files", "actions"]);
  assert.deepEqual(options.tabs.map((tab) => tab.placeholder), [
    "Search everything",
    "Search open buffers",
    "Search files",
    "Search actions",
  ]);
  const [all, files, actions] = host.pickerRows();
  assert.equal(all?.length, 3, "an empty All tab lists files only");
  assert.deepEqual(files?.map((row) => row.label), all?.map((row) => row.label));
  assert.ok(actions?.some((row) => row.id === "command::demo.save" && row.label === "Save Everything"));
  assert.ok(actions?.every((row) => row.id.startsWith("command:")));
});

test("typing lists matching files, then actions, in the All tab", async () => {
  await commands.register("demo.main", async () => {}, { title: "Main Action" });
  host.query("main");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);

  const typed = host.pickerRows()[1];
  assert.deepEqual(typed?.map((row) => row.label), ["main.ts", "Main Action"]);
  assert.deepEqual(typed?.[1]?.labelMatches, [[0, 4]]);
  assert.equal(typed?.[1]?.icon, undefined);
});

test("a keyword finds its command below title hits, with no highlight and no duplicate row", async () => {
  await commands.register("demo.discard", async () => {}, { title: "Discard Everywhere", keywords: ["revert", "undo changes"] });
  await commands.register("demo.revert-file", async () => {}, { title: "Revert File" });
  host.selectTab("actions");
  host.query("revert");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);

  const [rows] = host.pickerRows().slice(-1);
  assert.deepEqual(rows?.map((row) => row.label), ["Revert File", "Discard Everywhere"]);
  assert.deepEqual(rows?.[1]?.labelMatches, []);

  host.query("discard");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  const [titled] = host.pickerRows().slice(-1);
  assert.deepEqual(titled?.map((row) => row.label), ["Discard Everywhere"]);
});

test("the row of a command that shows a picker names the command, so it opens in place", async () => {
  await commands.register("demo.pick", async () => {}, { title: "Pick Thing", opens: true });
  await commands.register("demo.plain", async () => {}, { title: "Plain Thing" });
  host.selectTab("actions");
  host.query("thing");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  const [rows] = host.pickerRows().slice(-1);
  assert.deepEqual(
    rows?.map((row) => [row.label, row.command]),
    [["Pick Thing", "demo.pick"], ["Plain Thing", undefined]],
  );
});

test("a command that shows a picker ranks first once run", async () => {
  let ran = 0;
  await commands.register("demo.rerun", async () => {}, { title: "Rerun Thing" });
  await commands.register("demo.run", async () => void ran++, { title: "Run Thing", opens: true });
  assert.deepEqual((await search("actions", "demo.r")).at(-1), ["Rerun Thing", "Run Thing"]);

  host.selectTab("actions");
  host.acceptCommandRow("command::demo.run");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  assert.equal(ran, 1);
  assert.deepEqual((await search("actions", "demo.r")).at(-1), ["Run Thing", "Rerun Thing"]);
});

test("choosing an action runs it and choosing a file opens it", async () => {
  let ran = 0;
  await commands.register("demo.run", async () => { ran += 1; }, { title: "Run Me" });
  host.answer("showPicker", { kind: "selected", id: "command::demo.run" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  assert.equal(ran, 1);

  host.answer("showPicker", { kind: "selected", id: `file::${ROOT}/README.md` });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  assert.deepEqual(
    host.documentIds().map((id) => host.document(id).resourceUri),
    [`${ROOT}/README.md`],
  );
});

test("actions are ordered by title, recently run ones first, and recency breaks ties", async () => {
  for (const [name, title] of [["demo.a", "Alpha"], ["demo.b", "Save"], ["demo.c", "Gamma"], ["demo.d", "Save"]] as const) {
    await commands.register(name, async () => {}, { title });
  }
  host.answer("showPicker", { kind: "selected", id: "command::demo.d" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);

  const [empty, typed] = (await search("actions", "save")).slice(-2);
  const demo = new Set(["Alpha", "Save", "Gamma"]);
  assert.deepEqual(empty?.filter((label) => demo.has(label)), ["Save", "Alpha", "Gamma", "Save"]);
  assert.deepEqual(typed?.filter((label) => demo.has(label)), ["Save", "Save"]);
  assert.deepEqual(
    host.pickerRows().slice(-1)[0]?.filter((row) => row.label === "Save").map((row) => row.id),
    ["command::demo.d", "command::demo.b"],
  );
});

test("an action matches on its name though the name is not shown", async () => {
  await commands.register("demo.frobnicate", async () => {}, { title: "Tidy Up" });
  const [, matched] = await search("actions", "frobn");
  assert.deepEqual(matched, ["Tidy Up"]);
});

test("an action shows the binding of the view the picker opened from, and none for the pickers", async () => {
  await commands.register("demo.copy", async () => {}, { title: "Copy It" });
  await commands.register("workbench.show-command-palette", async () => {}, { title: "Show Command Palette" });
  await activate(`${ROOT}/src/main.ts`);
  host.bindKey("demo.copy", "⌘C");
  host.selectTab("actions");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);

  const actions = host.pickerRows()[1];
  assert.equal(actions?.find((row) => row.label === "Copy It")?.hint, "⌘C");
  assert.deepEqual(
    actions?.filter((row) => /Search Everywhere|Go to File|Command Palette/.test(row.label)),
    [],
  );
});

/** Opens the file in a tab and reports it as the active one. */
async function activate(uri: string | null, text = "") {
  const [window] = host.windowTargets();
  const id = host.addDocument({ ...(uri === null ? {} : { uri }), text });
  host.present(window!, id);
  await host.emit({
    type: "activeTargetChanged",
    activeWindow: window!,
    activeTarget: host.tabTarget(window!, host.documentsIn(window!).length - 1),
  });
  return id;
}

async function search(tab: string | undefined, ...queries: string[]) {
  host.query(...queries);
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: tab === undefined ? null : { tab } });
  return host.pickerRows().map((rows) => rows.map((row) => row.label));
}

test("Go to Buffer opens Search Everywhere on Buffers", async () => {
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_BUFFER_COMMAND);
  const [shown] = host.prompts();
  assert.equal((shown?.options as { initialTab: string }).initialTab, "buffers");
});

test("Go to File and Search Everywhere start on their own tabs", async () => {
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "actions" } });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "nowhere" } });
  const initial = host.prompts().map((prompt) => (prompt.options as { initialTab?: string }).initialTab);
  assert.deepEqual(initial, [undefined, "actions", undefined]);
});

test("the Buffers tab lists open documents, the current one last", async () => {
  await activate(`${ROOT}/src/main.ts`);
  await activate(null);
  await activate(`${ROOT}/README.md`);
  await activate(`${ROOT}/src/ui/button.ts`);
  host.selectTab("buffers");

  const [, buffers] = await search(undefined);
  assert.deepEqual(buffers, ["README.md", "Untitled", "main.ts", "button.ts"]);
});

test("Buffers match on the title", async () => {
  await activate(`${ROOT}/src/main.ts`);
  await activate(`${ROOT}/README.md`);
  host.selectTab("buffers");

  const [, , matched] = await search(undefined, "main");
  assert.deepEqual(matched, ["main.ts"]);
});

test("choosing a buffer shows that document", async () => {
  const main = await activate(`${ROOT}/src/main.ts`);
  await activate(`${ROOT}/README.md`);
  host.answer("showPicker", { kind: "selected", id: `buffer::${main}` });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "buffers" } });

  const info = await windows.get(host.windowTargets()[0]!);
  const pane = info!.panes[0]!;
  assert.equal(pane.tabs.find((tab) => tab.target === pane.selected)?.document, main);
});

test("All lists buffers, then files, once each", async () => {
  await activate(`${ROOT}/src/main.ts`, "x");
  await activate(`${ROOT}/README.md`);

  const [all] = await search("all");
  assert.deepEqual(all, ["main.ts", "README.md", "button.ts"]);
});

test("a bare :N lists only the line row, and text:N matches on the text", async () => {
  await activate(`${ROOT}/src/main.ts`, "a\nb\nc\n");
  const [empty, colon, bare, withColumn] = await search("files", ":", ":2", ":2:1");
  assert.deepEqual(empty?.includes("Go to line 2"), false);
  assert.deepEqual(colon, ["1 of 4 lines"]);
  assert.deepEqual(bare, ["Go to line 2"]);
  assert.deepEqual(withColumn, ["Go to line 2, character 1"]);
  // Each is a picker of its own: a leading `:` moves the tab to Line.
  const withText = (await search("files", "butt:3")).at(-1);
  const noLine = (await search("files", "butt:")).at(-1);
  assert.deepEqual(withText, ["button.ts"]);
  assert.deepEqual(noLine, ["button.ts"]);
});

const TEXT = "first\n\tsecond é😀 line\nthird\n";
const ORIGINAL = { anchor: 2, caret: 4, top: 6, scrollX: 3 };
const offset = (text: string) => new TextEncoder().encode(text).length;
const LINE_2 = offset("first\n");
const LINE_3 = offset("first\n\tsecond é😀 line\n");

async function lineEditor() {
  await activate(`${ROOT}/src/main.ts`, TEXT);
  host.setEditorView(ORIGINAL);
}

test("the Line tab previews each location, centered, and Enter keeps the last", async () => {
  await lineEditor();
  host.query("2", "2:9", ":2,10");
  host.answer("showPicker", { kind: "selected", id: "line::2,10" });
  await host.run(GO_TO_LINE_COMMAND);

  const [shown] = host.prompts();
  const options = shown?.options as { initialTab: string; tabs: { id: string; placeholder?: string }[] };
  assert.equal(options.initialTab, "line");
  assert.deepEqual(options.tabs.at(-1), { id: "line", label: "Line", placeholder: "1:5" });
  assert.deepEqual(host.pickerRows().map((rows) => rows.map((row) => row.label)), [
    ["1 of 4 lines"],
    ["Go to line 2"],
    ["Go to line 2, character 9"],
    ["Go to line 2, character 10"],
  ]);
  const caret = LINE_2 + offset("\tsecond é");
  assert.deepEqual(host.editorView(), { ...ORIGINAL, anchor: caret, caret });
  assert.equal(host.editorReveal(), "center");
  assert.equal(host.editorJumped(), true);
});

test("lines and columns past the end clamp", async () => {
  await lineEditor();
  host.query("3:99", "99:2");
  host.answer("showPicker", { kind: "selected", id: "line::99:2" });
  await host.run(GO_TO_LINE_COMMAND);

  assert.deepEqual(host.pickerRows().slice(1).map((rows) => rows[0]?.label), [
    "Go to line 3, character 6",
    "Go to line 4, character 1",
  ]);
  const end = offset(TEXT);
  assert.deepEqual(host.editorView(), { ...ORIGINAL, anchor: end, caret: end });
});

test("dismissing restores the view exactly", async () => {
  await lineEditor();
  host.query("3");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_LINE_COMMAND);

  assert.equal(host.pickerRows().at(-1)?.[0]?.label, "Go to line 3");
  assert.deepEqual(host.editorView(), ORIGINAL);
});

test("a query that is not a location restores the view and shows the usage", async () => {
  await lineEditor();
  host.query("3", "3x");
  host.answer("showPicker", { kind: "selected", id: "line::3x" });
  await host.run(GO_TO_LINE_COMMAND);

  assert.deepEqual(host.pickerRows().slice(1).map((rows) => rows[0]?.label), ["Go to line 3", "1 of 4 lines"]);
  assert.deepEqual(host.editorView(), ORIGINAL);
});

test("Enter on a location newer than the last preview still goes there", async () => {
  await lineEditor();
  host.answer("showPicker", { kind: "selected", id: "line::3" });
  await host.run(GO_TO_LINE_COMMAND);

  assert.deepEqual(host.editorView(), { ...ORIGINAL, anchor: LINE_3, caret: LINE_3 });
});

test("the placeholder is the caret position in scalar values", async () => {
  await activate(`${ROOT}/src/main.ts`, TEXT);
  const caret = LINE_2 + offset("\tsecond é😀");
  host.setEditorView({ anchor: caret, caret });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_LINE_COMMAND);

  const [shown] = host.prompts();
  assert.equal((shown?.options as { tabs: { placeholder?: string }[] }).tabs.at(-1)?.placeholder, "2:11");
  assert.equal(host.pickerRows()[0]?.[0]?.label, "2 of 4 lines");
});

test("a bare :N previews in any tab and moves the picker to Line, and deleting the colon goes back", async () => {
  await lineEditor();
  host.query(":3", "butt");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "files" } });
  assert.deepEqual(host.pickerRows().map((rows) => rows[0]?.label), ["README.md", "Go to line 3", "button.ts"]);
  assert.deepEqual(host.pickerTabs(), ["files", "line", "files"]);
  assert.deepEqual(host.editorView(), ORIGINAL);

  host.query(":3");
  host.answer("showPicker", { kind: "selected", id: "line::3" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "files" } });
  assert.deepEqual(host.editorView(), { ...ORIGINAL, anchor: LINE_3, caret: LINE_3 });
});

const range = (startByteOffset: number, endByteOffset: number) => ({ startByteOffset, endByteOffset });

// A struct with two methods, then a function, as a Rust file would give.
const SYMBOLS_TEXT = "struct Shape {}\nimpl Shape {\n  fn area() {}\n  fn name() {}\n}\nfn main() {}\n";

async function symbolsEditor() {
  const id = await activate(`${ROOT}/src/shape.rs`, SYMBOLS_TEXT);
  const at = (name: string) => SYMBOLS_TEXT.indexOf(name);
  const symbol = (name: string, kind: SymbolKind, from: number, to: number, children: DocumentSymbol[] = []) => ({
    name,
    kind,
    range: range(from, to),
    nameRange: range(at(name), at(name) + name.length),
    children,
  });
  host.setSymbols(id, [
    symbol("Shape", "struct", 0, 15),
    {
      ...symbol("Shape", "implementation", 16, 62, [
        symbol("area", "method", 31, 44),
        symbol("name", "method", 47, 60),
      ]),
      nameRange: range(at("Shape {\n  fn area"), at("Shape {\n  fn area") + 5),
    },
    symbol("main", "function", 63, 75),
  ]);
  host.setEditorView(ORIGINAL);
  return id;
}

const SECOND_SHAPE = SYMBOLS_TEXT.indexOf("Shape {\n  fn area");
const symbolRow = (offset: number) => `symbol::${offset}`;

test("Go to Symbol lists the symbols in document order with their containers", async () => {
  await symbolsEditor();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_SYMBOL_COMMAND);

  const [shown] = host.prompts();
  const options = shown?.options as { initialTab: string; tabs: { id: string; label: string }[] };
  assert.equal(options.initialTab, "symbols");
  assert.deepEqual(options.tabs.slice(-2).map((tab) => tab.id), ["symbols", "line"]);
  assert.deepEqual(host.pickerRows()[0]?.map((row) => [row.label, row.icon, row.description, row.hint]), [
    ["Shape", "symbol.struct", null, ":1"],
    ["Shape", "symbol.implementation", null, ":2"],
    ["area", "symbol.method", "Shape", ":3"],
    ["name", "symbol.method", "Shape", ":4"],
    ["main", "symbol.function", null, ":6"],
  ]);
});

test("typing matches symbols on their names, and `@` does so in any tab", async () => {
  await symbolsEditor();
  host.query("ar", "@na", "@");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "symbols" } });
  const [, typed, prefixed, bare] = host.pickerRows();
  assert.deepEqual(typed?.map((row) => row.label), ["area"]);
  assert.deepEqual(typed?.[0]?.labelMatches, [[0, 2]]);
  assert.deepEqual(prefixed?.map((row) => row.label), ["name"]);
  assert.equal(bare?.length, 5);

  host.query("@main", "mai", "@");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { arguments: { tab: "files" } });
  assert.deepEqual(host.pickerRows().at(-3)?.map((row) => row.id), [symbolRow(SYMBOLS_TEXT.indexOf("main"))]);
  // The prefix switches the picker to Symbols, deleting it goes back to the
  // tab it came from, and a second prefix switches again.
  assert.deepEqual(host.pickerTabs().slice(-4), ["files", "symbols", "files", "symbols"]);
});

test("highlighting a symbol previews it, Enter keeps it, and dismissing restores the view", async () => {
  await symbolsEditor();
  const main = SYMBOLS_TEXT.indexOf("main");
  host.highlight(symbolRow(SECOND_SHAPE), symbolRow(main));
  host.answer("showPicker", { kind: "selected", id: symbolRow(main) });
  await host.run(GO_TO_SYMBOL_COMMAND);
  assert.deepEqual(host.editorView(), { ...ORIGINAL, anchor: main, caret: main });
  assert.equal(host.editorReveal(), "center");

  await symbolsEditor();
  host.highlight(symbolRow(main), null);
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_SYMBOL_COMMAND);
  assert.deepEqual(host.editorView(), ORIGINAL);

  host.highlight(symbolRow(main));
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_SYMBOL_COMMAND);
  assert.deepEqual(host.editorView(), ORIGINAL);
});

test("a document without symbols lists none, and Go to Symbol needs an editor view", async () => {
  await activate(`${ROOT}/src/main.ts`, TEXT);
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(GO_TO_SYMBOL_COMMAND);
  assert.deepEqual(host.pickerRows()[0], []);

  assert.deepEqual(host.commandWhen(GO_TO_SYMBOL_COMMAND), ["view:editor"]);
});

test("without an editor there is no Line tab, and Go to Line needs an editor view", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { window });
  const options = host.prompts().at(-1)?.options as { tabs: { id: string }[] };
  assert.deepEqual(options.tabs.map((tab) => tab.id), ["all", "buffers", "files", "actions"]);

  assert.deepEqual(host.commandWhen(GO_TO_LINE_COMMAND), ["view:editor"]);
});

test("choosing a buffer or file with a line goes there, clamped to the text", async () => {
  const main = await activate(`${ROOT}/src/main.ts`, "ab\ncd\nef");
  await activate(`${ROOT}/README.md`);
  host.answer("showPicker", { kind: "selected", id: `buffer:3:${main}` });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  assert.equal(host.editorView().caret, 6);

  host.answer("showPicker", { kind: "selected", id: `file:99:${ROOT}/src/main.ts` });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  assert.equal(host.editorView().caret, 6);
});

async function providerRows(list: "files" | "buffers" | "actions", query: string) {
  return (await workspace.client())[list](query);
}

test("the workspace contract's files lists the rows of the Files tab with file URIs as IDs", async () => {
  host.query("butt");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(COMMAND);
  const [, tab] = host.pickerRows();

  const rows = await providerRows("files", "butt");
  assert.deepEqual(rows, tab?.map((row) => ({ ...row, id: row.id.replace(/^file::/, "") })));
  assert.deepEqual(rows.map((row) => row.id), [`${ROOT}/src/ui/button.ts`]);
});

test("the workspace contract's files puts recent files first and labels several roots", async () => {
  host.seedFile("file:///work/lib/util.ts", "util");
  host.setRoots(host.windowTargets()[0]!, [ROOT, "file:///work/lib"]);
  const recent = `${ROOT}/README.md`;
  await history.record("recent-files", recent);

  const rows = await providerRows("files", "");
  assert.equal(rows[0]?.id, recent);
  assert.equal(rows[0]?.description, "app");
  assert.ok(rows.some((row) => row.id === "file:///work/lib/util.ts" && row.description === "lib"));
});

test("the workspace contract's buffers matches the picker's tab with document IDs", async () => {
  await documents.open(`${ROOT}/src/main.ts`);
  host.selectTab("buffers");
  host.query("main");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  const tab = host.pickerRows().at(-1);

  const rows = await providerRows("buffers", "main");
  const [document] = host.documentIds();
  assert.deepEqual(rows.map((row) => [row.id, row.label]), [[document, "main.ts"]]);
  assert.deepEqual(rows, tab?.map((row) => ({ ...row, id: row.id.replace(/^buffer::/, "") })));
});

test("the workspace contract's actions matches the picker's tab with command names", async () => {
  host.selectTab("actions");
  host.query("open rec");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  const tab = host.pickerRows().at(-1);

  const rows = await providerRows("actions", "open rec");
  assert.ok(rows.some((row) => row.id === "workspace.open-recent"));
  assert.deepEqual(rows, tab?.map((row) => ({ ...row, id: row.id.replace(/^command::/, "") })));
});
