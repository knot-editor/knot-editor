import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, history } from "knot";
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

test("the row of a command that shows a picker names the command, so it opens in place", async () => {
  await commands.register("demo.pick", async () => {}, { title: "Pick Thing", opens: true });
  await commands.register("demo.plain", async () => {}, { title: "Plain Thing" });
  host.selectTab("actions");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  const [rows] = host.pickerRows().slice(-1);
  assert.deepEqual(
    rows?.filter((row) => row.label.endsWith("Thing")).map((row) => [row.label, row.command]),
    [["Pick Thing", "demo.pick"], ["Plain Thing", undefined]],
  );
});

test("a command that shows a picker ranks first once run", async () => {
  let ran = 0;
  await commands.register("demo.rerun", async () => {}, { title: "Rerun Thing" });
  await commands.register("demo.run", async () => void ran++, { title: "Run Thing", opens: true });
  assert.deepEqual((await search("actions", "")).at(-1)?.filter((label) => label.endsWith("Thing")), ["Rerun Thing", "Run Thing"]);

  host.selectTab("actions");
  host.acceptCommandRow("command::demo.run");
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND);
  assert.equal(ran, 1);
  assert.deepEqual((await search("actions", "")).at(-1)?.filter((label) => label.endsWith("Thing")), ["Run Thing", "Rerun Thing"]);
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

  const [empty] = (await search("actions")).slice(-1);
  const demo = new Set(["Alpha", "Save", "Gamma"]);
  assert.deepEqual(empty?.filter((label) => demo.has(label)), ["Save", "Alpha", "Gamma", "Save"]);
  assert.deepEqual(
    host.pickerRows().slice(-1)[0]?.filter((row) => row.label === "Save").map((row) => row.id),
    ["command::demo.d", "command::demo.b"],
  );
});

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

test("the workspace contract's buffers lists open documents, the current one last", async () => {
  await activate(`${ROOT}/src/main.ts`);
  await activate(null);
  await activate(`${ROOT}/README.md`);
  await activate(`${ROOT}/src/ui/button.ts`);

  const buffers = (await providerRows("buffers", "")).map((row) => row.label);
  assert.deepEqual(buffers, ["README.md", "Untitled", "main.ts", "button.ts"]);
});

test("without an editor there is no Line tab, and Go to Line needs an editor view", async () => {
  const window = host.openWindow({ roots: [ROOT] });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(SEARCH_EVERYWHERE_COMMAND, { window });
  const options = host.prompts().at(-1)?.options as { tabs: { id: string }[] };
  assert.deepEqual(options.tabs.map((tab) => tab.id), ["all", "buffers", "files", "actions"]);

  assert.deepEqual(host.commandWhen(GO_TO_LINE_COMMAND), ["view:editor"]);
});

async function providerRows(list: "files" | "buffers" | "actions", query: string) {
  return (await workspace.client())[list](query);
}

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

