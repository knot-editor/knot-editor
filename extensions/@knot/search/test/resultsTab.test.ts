import assert from "node:assert/strict";
import { beforeEach, mock, test } from "node:test";
import type { ExtensionBuffer } from "knot";
import * as host from "knot/testing";
import { FIND_IN_FILES_COMMAND, start } from "../src/extension.js";
import { POPUP_LIMIT } from "../src/findInFiles.js";
import { SEARCHING, TYPING_DELAY_MS } from "../src/options.js";
import { NEXT_RESULT, PREVIOUS_RESULT, REFRESH_RESULTS, RESULTS_BAR } from "../src/resultsTab.js";
import type { ResultMatch } from "../src/results.js";
import { rowId } from "../src/rows.js";
import { settle, typeInResults } from "./typing.js";

const ROOT = "file:///work/app";
const MAIN = `${ROOT}/src/main.rs`;

beforeEach(async () => {
  host.reset();
  host.seedFile(MAIN, "fn main() {\n    let é = Main;\n    main();\n}\n");
  host.seedFile(`${ROOT}/README.md`, "Run main.\n");
  host.openWindow({ roots: [ROOT] });
  await start();
});

/** Opens a results tab from the popup as Cmd+Enter would. */
async function openTab(query: string, highlighted: string | null = null, toggled: string[] = []) {
  host.answer("showPicker", { kind: "query", query, toggled, highlighted });
  await host.run(FIND_IN_FILES_COMMAND);
  const composite = host.composites().at(-1)!;
  const editor = composite.layout.children[0] as { buffer: ExtensionBuffer };
  return { composite, buffer: editor.buffer };
}

async function text(buffer: ExtensionBuffer) {
  return (await buffer.snapshot()).text;
}

function field(id: string) {
  return host.editorBars().bars.find((bar) => bar.id === RESULTS_BAR)?.fields.find((candidate) => candidate.id === id)?.text;
}

function message() {
  return host.editorBars().bars.find((bar) => bar.id === RESULTS_BAR)?.message;
}

test("the popup's footer offers the tab and counts the lines it lists", async () => {
  host.query("main");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);
  const footers = host.pickerFooters();
  assert.match(footers[0] ?? "", /Open a search tab$/);
  assert.match(footers.at(-1) ?? "", /Open results in a tab · 4 matching lines$/);
});

test("Cmd+Enter opens a tab listing the results, the caret on the highlighted match", async () => {
  const highlighted = rowId({ uri: MAIN, document: null, line: 1, start: 12, end: 16 });
  const { composite, buffer } = await openTab("main", highlighted);
  assert.equal(composite.tab.title, "Find: main");
  assert.equal(composite.kind, "search.results");
  assert.equal(
    await text(buffer),
    "README.md\n  1: Run main.\n\nsrc/main.rs\n  1: fn main() {\n  2: let é = Main;\n  3: main();\n",
  );
  assert.equal(message(), "4 matches in 2 files");
  // The bar starts with the popup's search, and the text keeps the focus.
  assert.equal(field("query"), "main");
  assert.equal(host.editorBars().focus, null);
  // The caret starts on "Main", after "  2: let é = ".
  const caret = Buffer.byteLength("README.md\n  1: Run main.\n\nsrc/main.rs\n  1: fn main() {\n  2: let é = ");
  assert.equal(host.editorView().caret, caret);
  const actions = host.lineActions(buffer);
  assert.equal(actions[3] === null || typeof actions[3] === "string" ? null : actions[3]!.name, "search.open-result");
  assert.equal(actions[2], null);
});

test("the tab shows the popup's complete results without searching again", async () => {
  host.query("main");
  const highlighted = rowId({ uri: MAIN, document: null, line: 2, start: 4, end: 8 });
  const { buffer } = await openTab("main", highlighted);
  assert.deepEqual(host.textSearchGroups(), ["popup"]);
  assert.equal(
    await text(buffer),
    "README.md\n  1: Run main.\n\nsrc/main.rs\n  1: fn main() {\n  2: let é = Main;\n  3: main();\n",
  );
  assert.equal(message(), "4 matches in 2 files");
  const caret = Buffer.byteLength("README.md\n  1: Run main.\n\nsrc/main.rs\n  1: fn main() {\n  2: let é = Main;\n  3: ");
  assert.equal(host.editorView().caret, caret);
});

test("the tab shows the popup's capped results at once and replaces them when its search ends", async () => {
  const lines = POPUP_LIMIT + 5;
  host.seedFile(MAIN, "hit\n".repeat(lines));
  host.query("hit");
  const held = host.holdTextSearch("results:");
  const highlighted = rowId({ uri: MAIN, document: null, line: 3, start: 0, end: 3 });
  const opening = openTab("hit", highlighted);
  await held.reached;
  const composite = host.composites().at(-1)!;
  const buffer = (composite.layout.children[0] as { buffer: ExtensionBuffer }).buffer;
  assert.equal((await text(buffer)).split("\n").length - 2, POPUP_LIMIT);
  assert.equal(message(), SEARCHING);
  assert.equal(field("query"), "hit");
  const fourth = Buffer.byteLength(`src/main.rs\n${["1", "2", "3"].map((n) => `${n.padStart(5)}: hit\n`).join("")}`);
  assert.equal(host.editorView().caret, fourth + 7);
  held.release();
  await opening;
  assert.equal((await text(buffer)).split("\n").length - 2, lines);
  assert.equal(message(), `${lines} matches in 1 file`);
  assert.equal(host.editorView().caret, fourth + 7);
});

test("without the popup's results the bar shows before the search ends", async () => {
  const held = host.holdTextSearch("results:");
  const opening = openTab("main");
  await held.reached;
  assert.equal(field("query"), "main");
  assert.equal(message(), SEARCHING);
  held.release();
  await opening;
  assert.equal(message(), "4 matches in 2 files");
});

/** Seeds files a, b, and c, each with a "hit" line, for a search held in the tab. */
function seedHits() {
  for (const name of ["a", "b", "c"]) host.seedFile(`${ROOT}/${name}`, `hit ${name}\n`);
}

function openBuffer() {
  return (host.composites().at(-1)!.layout.children[0] as { buffer: ExtensionBuffer }).buffer;
}

const HITS = ["a\n  1: hit a\n", "a\n  1: hit a\n\nb\n  1: hit b\n", "a\n  1: hit a\n\nb\n  1: hit b\n\nc\n  1: hit c\n"];

test("results grow batch by batch, with a running count, and the caret stays", async () => {
  seedHits();
  const held = host.holdTextSearch("results:");
  const opening = openTab("hit");
  await held.reached;
  assert.equal(message(), SEARCHING);
  held.releaseBatch();
  await settle();
  const buffer = openBuffer();
  assert.equal(await text(buffer), HITS[0]);
  assert.equal(message(), `${SEARCHING} 1 match in 1 file`);
  const first = "a\n  1: ".length;
  assert.equal(host.editorView().caret, first);
  // A caret at the end of the text does not follow what is appended.
  const end = HITS[0]!.length;
  host.setEditorView({ anchor: end, caret: end });
  held.releaseBatch();
  await settle();
  assert.equal(await text(buffer), HITS[1]);
  assert.equal(message(), `${SEARCHING} 2 matches in 2 files`);
  assert.equal(host.editorView().caret, end);
  held.release();
  await opening;
  assert.equal(await text(buffer), HITS[2]);
  assert.equal(message(), "3 matches in 3 files");
  assert.equal(host.editorView().caret, end);
});

test("the highlighted match is selected once its batch arrives, unless the caret moved", async () => {
  seedHits();
  const highlighted = rowId({ uri: `${ROOT}/b`, document: null, line: 0, start: 0, end: 3 });
  const second = `${HITS[0]}\nb\n  1: `.length;
  for (const moved of [false, true]) {
    const held = host.holdTextSearch("results:");
    const opening = openTab("hit", highlighted);
    await held.reached;
    held.releaseBatch();
    await settle();
    assert.equal(host.editorView().caret, "a\n  1: ".length);
    if (moved) host.setEditorView({ anchor: 2, caret: 2 });
    held.releaseBatch();
    await settle();
    assert.equal(host.editorView().caret, moved ? 2 : second);
    held.release();
    await opening;
    assert.equal(host.editorView().caret, moved ? 2 : second);
  }
});

test("a tab opened while the popup searches starts with the lines listed and searches on", async () => {
  seedHits();
  host.query("hit");
  const popup = host.holdTextSearch("popup");
  const opening = openTab("hit", rowId({ uri: `${ROOT}/a`, document: null, line: 0, start: 0, end: 3 }));
  await popup.reached;
  popup.releaseBatch();
  await settle();
  const held = host.holdTextSearch("results:");
  host.settlePicker();
  await held.reached;
  const buffer = openBuffer();
  assert.equal(await text(buffer), HITS[0]);
  assert.equal(message(), SEARCHING);
  held.release();
  await opening;
  popup.release();
  assert.equal(await text(buffer), HITS[2]);
  assert.equal(message(), "3 matches in 3 files");
  assert.deepEqual(host.textSearchGroups().map((group) => group?.split(":")[0]), ["popup", "results"]);
});

test("a changed search keeps the old results until its first batch", async () => {
  seedHits();
  const { composite, buffer } = await openTab("main");
  const before = await text(buffer);
  const held = host.holdTextSearch("results:");
  await typeInResults("query", "hit");
  await held.reached;
  assert.equal(await text(buffer), before);
  assert.equal(message(), SEARCHING);
  held.releaseBatch();
  await settle();
  assert.equal(await text(buffer), HITS[0]);
  assert.equal(composite.tab.title, "Find: hit");
  held.release();
  await settle();
  assert.equal(await text(buffer), HITS[2]);
});

test("a changed search without matches clears the old results at its end", async () => {
  const { buffer } = await openTab("main");
  await typeInResults("query", "nowhere");
  assert.equal(await text(buffer), "");
  assert.equal(message(), "No matches");
});

test("Refresh never shows fewer lines until it ends", async () => {
  seedHits();
  const { buffer } = await openTab("hit");
  host.seedFile(`${ROOT}/d`, "hit d\n");
  host.seedFile(`${ROOT}/a`, "hit z\n");
  const held = host.holdTextSearch("results:");
  const refreshing = host.run(REFRESH_RESULTS);
  await held.reached;
  for (const count of ["1 match in 1 file", "2 matches in 2 files", "3 matches in 3 files"]) {
    held.releaseBatch();
    await settle();
    assert.equal(await text(buffer), HITS[2]);
    assert.equal(message(), `${SEARCHING} ${count}`);
  }
  held.releaseBatch();
  await settle();
  const grown = `${HITS[2]!.replace("hit a", "hit z")}\nd\n  1: hit d\n`;
  assert.equal(await text(buffer), grown);
  held.release();
  await refreshing;
  assert.equal(await text(buffer), grown);
  // At the end, fewer lines replace more.
  host.removeFile(`${ROOT}/d`);
  await host.run(REFRESH_RESULTS);
  assert.equal(await text(buffer), HITS[2]!.replace("hit a", "hit z"));
});

test("a search replaced midway shows only the later one's results", async () => {
  seedHits();
  const held = host.holdTextSearch("results:");
  const opening = openTab("hit");
  await held.reached;
  held.releaseBatch();
  await settle();
  await typeInResults("query", "Run");
  await opening;
  const buffer = openBuffer();
  assert.equal(await text(buffer), HITS[0]);
  held.release();
  await settle();
  assert.equal(await text(buffer), "README.md\n  1: Run main.\n");
  assert.equal(message(), "1 match in 1 file");
});

test("a tab closed midway ends its search quietly", async () => {
  seedHits();
  const held = host.holdTextSearch("results:");
  const opening = openTab("hit");
  await held.reached;
  held.releaseBatch();
  await settle();
  await host.closeComposite(host.composites().at(-1)!);
  held.releaseBatch();
  await opening;
});

test("an error after some batches keeps what was found and says so", async () => {
  seedHits();
  const held = host.holdTextSearch("results:");
  const opening = assert.rejects(openTab("hit"), { code: "ProviderFailure" });
  await held.reached;
  held.releaseBatch();
  await settle();
  host.failNext("files.searchText", "ProviderFailure");
  held.releaseBatch();
  await opening;
  assert.equal(await text(openBuffer()), HITS[0]);
  assert.equal(message(), "Search failed");
});

test("an empty query opens a tab with the bar's query field focused", async () => {
  const { composite, buffer } = await openTab("");
  assert.equal(composite.tab.title, "Find in Files");
  assert.equal(await text(buffer), "");
  assert.deepEqual(host.editorBars().focus, { bar: RESULTS_BAR, field: "query" });
});

test("a line opens its match, found again when the file changed", async () => {
  const { buffer } = await openTab("main", null, ["case"]);
  // "main();" on the third line moves down one line, and its indent changes.
  host.seedFile(MAIN, "fn main() {\n    let é = Main;\n\n  main();\n}\n");
  const action = host.lineActions(buffer)[5] as { name: string; arguments: ResultMatch };
  assert.equal(action.arguments.line, 2);
  await host.run(action.name, { arguments: action.arguments });
  const opened = host.documentIds().map((id) => host.document(id).resourceUri);
  assert.deepEqual(opened, [MAIN]);
  const start = Buffer.byteLength("fn main() {\n    let é = Main;\n\n  ");
  assert.deepEqual([host.editorView().anchor, host.editorView().caret], [start, start + 4]);
  assert.equal(host.editorJumped(), false);
});

test("the bar searches again as its query, files, and toggles change", async () => {
  const { composite, buffer } = await openTab("main");
  await typeInResults("query", "Main");
  assert.equal(composite.tab.title, "Find: Main");
  await host.clickBarControl(RESULTS_BAR, "case");
  assert.equal(await text(buffer), "src/main.rs\n  2: let é = Main;\n");
  assert.equal(host.editorBars().bars[0]!.toggles.find((toggle) => toggle.id === "case")!.active, true);
  await host.clickBarControl(RESULTS_BAR, "case");
  await typeInResults("files", "!*.rs");
  assert.equal(await text(buffer), "README.md\n  1: Run main.\n");
  await typeInResults("query", "(");
  await host.clickBarControl(RESULTS_BAR, "regex");
  assert.equal(await text(buffer), "");
  assert.match(message() ?? "", /regular expression|unclosed|group/i);
});

test("typing in the bar searches once, when it pauses, and a toggle flipped meanwhile searches at once", async () => {
  const { composite } = await openTab("main");
  const searches = host.textSearchGroups().length;
  await typeInResults("query", "M", "Ma", "Mai");
  assert.equal(composite.tab.title, "Find: Mai");
  assert.equal(host.textSearchGroups().length, searches + 1);

  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    await host.typeInBar(RESULTS_BAR, "query", "Main");
    await host.clickBarControl(RESULTS_BAR, "case");
    assert.equal(composite.tab.title, "Find: Main");
    mock.timers.tick(TYPING_DELAY_MS);
    await settle();
    assert.equal(host.textSearchGroups().length, searches + 2);
  } finally {
    mock.timers.reset();
  }
});

test("each tab and the popup search in a group of their own, so a new search cancels the last", async () => {
  host.query("main");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);
  const { composite } = await openTab("main");
  await typeInResults("query", "Main");
  await openTab("main");
  const [popup, ...tabs] = host.textSearchGroups();
  assert.equal(popup, "popup");
  assert.equal(tabs.length >= 3, true);
  assert.equal(tabs[0], tabs[1]);
  assert.notEqual(tabs[1], tabs.at(-1));
  assert.equal(composite.tab.title, "Find: Main");
});

test("Refresh searches again for the files as they are now", async () => {
  const { buffer } = await openTab("Run");
  host.seedFile(`${ROOT}/README.md`, "Run main.\nRun it.\n");
  await host.run(REFRESH_RESULTS);
  assert.equal(await text(buffer), "README.md\n  1: Run main.\n  2: Run it.\n");
  assert.equal(message(), "2 matches in 1 file");
});

test("Next and Previous Result step through the last tab's matches, wrapping, and open each", async () => {
  await openTab("main", null, ["case"]);
  const selected = () => [host.editorView().anchor, host.editorView().caret];
  const third = Buffer.byteLength("fn main() {\n    let é = Main;\n    ");
  // The caret starts on the first match, in README.md; Next opens the second.
  await host.run(NEXT_RESULT);
  assert.deepEqual(selected(), [3, 7]);
  // From the opened file, the keys step on through the tab used last.
  await host.run(NEXT_RESULT);
  assert.deepEqual(selected(), [third, third + 4]);
  await host.run(NEXT_RESULT);
  assert.equal(host.document(host.documentIds().at(-1)!).resourceUri, `${ROOT}/README.md`);
  assert.deepEqual(selected(), [4, 8]);
  await host.run(PREVIOUS_RESULT);
  assert.deepEqual(selected(), [third, third + 4]);
});

test("closing the tab stops the result keys", async () => {
  const { composite } = await openTab("main");
  await host.closeComposite(composite);
  assert.equal(await host.run(NEXT_RESULT), "unavailable");
});

test("an untitled document is listed in a tab and its match opens by focusing its tab", async () => {
  const id = host.addDocument({ text: "first\nAndrea was here\n" });
  const { buffer } = await openTab("andrea");
  assert.equal(await text(buffer), "[Untitled]\n  2: Andrea was here\n");
  const action = host.lineActions(buffer)[1] as { name: string; arguments: ResultMatch };
  assert.deepEqual([action.arguments.uri, action.arguments.document], [null, id]);
  await host.run(action.name, { arguments: action.arguments });
  assert.deepEqual([host.editorView().anchor, host.editorView().caret], [6, 12]);
});

test("a match of a closed untitled document opens nothing", async () => {
  const id = host.addDocument({ text: "andrea" });
  const { buffer } = await openTab("andrea");
  host.closeDocument(id);
  const action = host.lineActions(buffer)[1] as { name: string; arguments: ResultMatch };
  await host.run(action.name, { arguments: action.arguments });
  assert.deepEqual(host.documentIds(), []);
});
