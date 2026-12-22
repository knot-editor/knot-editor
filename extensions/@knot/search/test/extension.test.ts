import assert from "node:assert/strict";
import { beforeEach, mock, test } from "node:test";
import type { PickerAnswer, PickerOptions } from "knot";
import * as host from "knot/testing";
import { FIND_IN_FILES_COMMAND, start } from "../src/extension.js";
import { SEARCHING_DELAY_MS } from "../src/findInFiles.js";
import { TYPING_DELAY_MS } from "../src/options.js";

const ROOT = "file:///work/app";

beforeEach(async () => {
  host.reset();
  host.seedFile(`${ROOT}/src/main.rs`, "fn main() {\n    let é = Main;\n}\n");
  host.seedFile(`${ROOT}/README.md`, "Run main.\n");
  host.openWindow({ roots: [ROOT] });
  await start();
});

test("each query lists the matching lines under a header per file", async () => {
  host.query("main");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);

  const [empty, matched] = host.pickerRows();
  assert.deepEqual(empty, []);
  assert.deepEqual(matched?.map((row) => [row.label, row.hint, row.labelMatches]), [
    ["Run main.", "1", [[4, 8]]],
    ["fn main() {", "1", [[3, 7]]],
    ["let é = Main;", "2", [[8, 12]]],
  ]);
  assert.deepEqual(host.pickerSections()[1]?.map((section) => section.label), ["README.md", "src/main.rs"]);
});

test("rows grow batch by batch, and the footer says when the search ends", async () => {
  const held = host.holdTextSearch("popup");
  host.query("main");
  host.answer("showPicker", { kind: "dismissed" });
  const running = host.run(FIND_IN_FILES_COMMAND);
  await held.reached;
  held.releaseBatch();
  await new Promise(setImmediate);
  // The answer to the empty query, then the first file's.
  assert.deepEqual(host.pickerRows().map((rows) => rows.length), [0, 1]);
  held.releaseBatch();
  await new Promise(setImmediate);
  held.release();
  await running;
  assert.deepEqual(host.pickerRows().map((rows) => rows.length), [0, 1, 3, 3]);
  assert.deepEqual(host.pickerFooters().slice(1).map((footer) => footer?.split(" · ")[1]), [
    "Searching… 1 matching line",
    "Searching… 3 matching lines",
    "3 matching lines",
  ]);
});

test("a search without matches says so only at its end", async () => {
  const held = host.holdTextSearch("popup");
  host.query("nowhere");
  host.answer("showPicker", { kind: "dismissed" });
  const running = host.run(FIND_IN_FILES_COMMAND);
  await held.reached;
  assert.equal(host.pickerRows().length, 1);
  held.release();
  await running;
  assert.deepEqual(host.pickerRows().slice(1).map((rows) => rows.map((row) => row.label)), [["No matches"]]);
});

test("a search slow to find a match clears the rows and says it is searching", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const held = host.holdTextSearch("popup");
    host.query("main");
    host.answer("showPicker", { kind: "dismissed" });
    const running = host.run(FIND_IN_FILES_COMMAND);
    await new Promise(setImmediate);
    mock.timers.tick(TYPING_DELAY_MS);
    await held.reached;
    mock.timers.tick(SEARCHING_DELAY_MS - 1);
    await new Promise(setImmediate);
    assert.equal(host.pickerRows().length, 1);
    mock.timers.tick(1);
    await new Promise(setImmediate);
    assert.deepEqual(host.pickerRows()[1], []);
    assert.match(host.pickerFooters()[1] ?? "", / · Searching…$/);
    held.release();
    await running;
    assert.deepEqual(host.pickerRows().map((rows) => rows.length), [0, 0, 3, 3]);
  } finally {
    mock.timers.reset();
  }
});

test("typing searches only once it pauses, and a closed popup does not search", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    host.query("m");
    host.answer("showPicker", { kind: "dismissed" });
    const running = host.run(FIND_IN_FILES_COMMAND);
    await new Promise(setImmediate);
    const { onQuery } = host.prompts().at(-1)!.options as PickerOptions;
    const ask = (query: string) =>
      (onQuery!(query, null, []) as AsyncIterable<PickerAnswer>)[Symbol.asyncIterator]().next();
    const early = ask("ma");
    mock.timers.tick(TYPING_DELAY_MS - 1);
    const late = ask("main");
    mock.timers.tick(1);
    assert.equal((await early).done, true);
    assert.deepEqual(host.textSearchGroups(), []);
    mock.timers.tick(TYPING_DELAY_MS);
    assert.equal((await late).value.rows.length, 3);
    assert.deepEqual(host.textSearchGroups(), ["popup"]);
    // A flipped toggle searches without waiting.
    assert.equal((await ask("main")).value.rows.length, 3);
    await running;

    host.query("fn");
    host.answer("showPicker", { kind: "dismissed" });
    const closing = host.run(FIND_IN_FILES_COMMAND);
    await new Promise(setImmediate);
    host.settlePicker();
    await closing;
    mock.timers.tick(TYPING_DELAY_MS);
    await new Promise(setImmediate);
    assert.deepEqual(host.textSearchGroups(), ["popup", "popup"]);
  } finally {
    mock.timers.reset();
  }
});

test("the toggles set the search's options and stay set for the next search", async () => {
  host.query("main");
  host.flipToggle("case");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);
  assert.deepEqual(host.pickerRows().at(-1)?.map((row) => row.label), ["Run main.", "fn main() {"]);

  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);
  const toggles = (host.prompts().at(-1)?.options as { toggles: { id: string; toggled: boolean }[] }).toggles;
  assert.deepEqual(toggles.map((toggle) => [toggle.id, toggle.toggled]), [["case", true], ["word", false], ["regex", false]]);
});

test("an invalid regular expression lists its message", async () => {
  host.query("(");
  host.flipToggle("regex");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);
  const [row] = host.pickerRows().at(-1) ?? [];
  assert.equal(row?.disabled, true);
  assert.match(row?.label ?? "", /regular expression/);
});

test("choosing a row opens the file with the match selected", async () => {
  // "Main" on the second line, after the two-byte "é".
  host.answer("showPicker", { kind: "selected", id: `1:12:16::${ROOT}/src/main.rs` });
  await host.run(FIND_IN_FILES_COMMAND);

  assert.deepEqual(host.documentIds().map((id) => host.document(id).resourceUri), [`${ROOT}/src/main.rs`]);
  const start = "fn main() {\n    let é = ".length + 1;
  assert.deepEqual([host.editorView().anchor, host.editorView().caret], [start, start + 4]);
});

test("a window without roots says so", async () => {
  host.reset();
  host.openWindow({ roots: [] });
  await start();
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(FIND_IN_FILES_COMMAND);
  assert.equal(host.pickerRows()[0]?.[0]?.label, "Open a folder to search its files");
});

test("the command, the result, and the toggle keys are bound", () => {
  const bindings = host.bindings();
  const keys = bindings.map((binding) => binding.key ?? "");
  assert.ok(keys.some((key) => key.endsWith("-shift-f")));
  assert.ok(keys.includes("f4") && keys.includes("shift-f4"));
  // The toggles of the popup and of a results tab's bar.
  const toggles = bindings.filter((binding) => /-alt-[cwr]$/.test(binding.key ?? ""));
  assert.deepEqual(toggles.map((binding) => binding.view), ["picker", "bar", "picker", "bar", "picker", "bar"]);
});
