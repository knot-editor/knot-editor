import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import type { JsonValue, PickerRow } from "knot";
import * as host from "knot/testing";
import { projects } from "@knot/projects";
import { CLEAR_RECENT_COMMAND, OPEN_RECENT_ALL_COMMAND, OPEN_RECENT_COMMAND, start } from "../src/extension.js";

const ROOT = "file:///work/app";
let window: ReturnType<typeof host.openWindow>;

async function activate(uri: string) {
  const id = host.addDocument({ uri });
  host.present(window, id);
  const tabs = host.documentsIn(window).length;
  await host.emit({
    type: "activeTargetChanged",
    activeWindow: window,
    activeTarget: host.tabTarget(window, tabs - 1),
  });
}

type Shown = { title: string; items?: readonly PickerRow[]; initialTab?: string };

async function shown(command = OPEN_RECENT_COMMAND, argument: JsonValue = null): Promise<Shown> {
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(command, { arguments: argument });
  const options = host.prompts().at(-1)?.options as Shown;
  assert.equal(options.title, "Open Recent");
  return options;
}

async function rows() {
  return ((await shown()).items ?? []).filter((row) => row.tabs?.includes("all"));
}

const inTab = (items: readonly PickerRow[], tab: string) =>
  items.filter((row) => row.tabs?.includes(tab)).map((row) => row.label);

beforeEach(async () => {
  host.reset();
  for (const name of ["a.ts", "b.ts", "src/c.ts"]) host.seedFile(`${ROOT}/${name}`, name);
  host.seedFile("file:///elsewhere/my%20dir/x.ts", "outside");
  window = host.openWindow({ roots: [ROOT] });
  await start();
});

test("lists every recent file newest first, including the current one and files outside the roots", async () => {
  await activate(`${ROOT}/a.ts`);
  await activate("file:///elsewhere/my%20dir/x.ts");
  await activate(`${ROOT}/src/c.ts`);

  const listed = await rows();
  assert.deepEqual(listed.map((row) => [row.label, row.description]), [
    ["c.ts", "src"],
    ["x.ts", "/elsewhere/my dir"],
    ["a.ts", null],
  ]);
});

test("several roots prefix the description with the root name", async () => {
  host.seedFile("file:///work/lib/util.ts", "util");
  host.setRoots(host.windowTargets()[0]!, [ROOT, "file:///work/lib"]);
  await activate(`${ROOT}/src/c.ts`);
  await activate("file:///work/lib/util.ts");

  assert.deepEqual((await rows()).map((row) => row.description), ["lib", "app/src"]);
});

test("choosing a row opens that file", async () => {
  await activate(`${ROOT}/a.ts`);
  host.answer("showPicker", { kind: "selected", id: `${ROOT}/a.ts` });
  const before = host.documentIds().length;
  await host.run(OPEN_RECENT_COMMAND);
  assert.ok(host.documentIds().some((id) => host.document(id).resourceUri === `${ROOT}/a.ts`));
  assert.ok(host.documentIds().length >= before);
});

test("a window without roots still lists", async () => {
  host.reset();
  window = host.openWindow();
  host.seedFile("file:///elsewhere/y.ts", "y");
  await start();
  await activate("file:///elsewhere/y.ts");

  assert.deepEqual((await rows()).map((row) => row.label), ["y.ts"]);
});

test("files that no longer exist are left out and forgotten", async () => {
  await activate(`${ROOT}/a.ts`);
  await activate("file:///elsewhere/my%20dir/x.ts");
  await activate(`${ROOT}/b.ts`);
  host.removeFile(`${ROOT}/a.ts`);
  host.removeFile("file:///elsewhere/my%20dir/x.ts");

  assert.deepEqual((await rows()).map((row) => row.label), ["b.ts"]);
  assert.deepEqual(host.records()["history/recent-files"], [`${ROOT}/b.ts`]);
});

test("an ignored file the listing hides stays when it exists", async () => {
  host.seedFile(`${ROOT}/.git/h.ts`, "h");
  await activate(`${ROOT}/.git/h.ts`);

  assert.deepEqual((await rows()).map((row) => row.label), ["h.ts"]);
});

test("a provider failure keeps the entry", async () => {
  await activate(`${ROOT}/a.ts`);
  host.removeFile(`${ROOT}/a.ts`);
  host.failNext("files.list", "ProviderFailure");
  host.failNext("files.stat", "ProviderFailure");

  assert.deepEqual((await rows()).map((row) => row.label), ["a.ts"]);
});

test("Clear Recent Files empties the list", async () => {
  await activate(`${ROOT}/a.ts`);
  await host.run(CLEAR_RECENT_COMMAND);

  assert.deepEqual(await rows(), []);
});

test("every row has a file icon", async () => {
  await activate(`${ROOT}/a.ts`);
  await activate("file:///elsewhere/my%20dir/x.ts");

  assert.deepEqual((await rows()).map((row) => row.icon), [{ file: "x.ts" }, { file: "a.ts" }]);
});

test("This Project lists the files under the roots and All Projects lists all", async () => {
  await activate(`${ROOT}/a.ts`);
  await activate("file:///elsewhere/my%20dir/x.ts");
  await activate(`${ROOT}/src/c.ts`);

  const items = await rows();
  const all = (await shown()).items ?? [];
  assert.deepEqual(inTab(all, "project"), ["c.ts", "a.ts"]);
  assert.deepEqual(inTab(items, "all"), ["c.ts", "x.ts", "a.ts"]);
});

test("the tab argument picks the initial tab and the All Projects command starts on it", async () => {
  await activate(`${ROOT}/a.ts`);

  assert.equal((await shown()).initialTab, undefined);
  assert.equal((await shown(OPEN_RECENT_COMMAND, { tab: "all" })).initialTab, "all");
  assert.equal((await shown(OPEN_RECENT_ALL_COMMAND)).initialTab, "all");
});

test("a file under the home directory shows it as ~", async () => {
  host.setHomeUri("file:///elsewhere");
  await activate("file:///elsewhere/my%20dir/x.ts");

  assert.deepEqual((await rows()).map((row) => row.description), ["~/my dir"]);
});

const ALPHA = { id: "a", name: "Alpha", badge: { text: "AL", color: "project.color2" } };

async function serveOwners(owned: (uri: string) => typeof ALPHA | null) {
  await projects.serve({ owners: (uris) => uris.map(owned) });
}

test("All Projects rows carry the badge of their owner and This Project rows none", async () => {
  await serveOwners((uri) => (uri.startsWith(ROOT) ? ALPHA : null));
  await activate(`${ROOT}/a.ts`);
  await activate("file:///elsewhere/my%20dir/x.ts");

  const options = await shown();
  assert.equal((options as { badgeSide?: string }).badgeSide, "end");
  const items = options.items ?? [];
  const byTab = (tab: string) => items.filter((row) => row.tabs?.includes(tab)).map((row) => [row.label, row.badge ?? null]);
  assert.deepEqual(byTab("all"), [["x.ts", null], ["a.ts", ALPHA.badge]]);
  assert.deepEqual(byTab("project"), [["a.ts", null]]);
});

test("rows have no badge without a projects provider", async () => {
  await activate(`${ROOT}/a.ts`);

  assert.deepEqual((await shown()).items?.map((row) => row.badge ?? null), [null, null]);
});
