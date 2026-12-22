import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import type { ExtensionBuffer } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { FIND_IN_FOLDER_COMMAND, folderGlob } from "../src/findInFolder.js";
import { RESULTS_BAR } from "../src/resultsTab.js";
import { typeInResults } from "./typing.js";

const ROOT = "file:///work/app";
const OTHER = "file:///work/lib";

beforeEach(async () => {
  host.reset();
  host.seedFile(`${ROOT}/src/app/main.rs`, "fn main() {}\n");
  host.seedFile(`${ROOT}/src/lib.rs`, "fn main() {}\n");
  host.seedFile(`${OTHER}/src/app/main.rs`, "fn main() {}\n");
  host.openWindow({ roots: [ROOT, OTHER] });
  await start();
});

async function findIn(resource: { uri: string; kind: "file" | "folder" | "root" }) {
  host.setSelectedTreeItem("row", resource);
  return host.run(FIND_IN_FOLDER_COMMAND, { view: "explorer" });
}

function field(id: string) {
  return host.editorBars().bars.find((bar) => bar.id === RESULTS_BAR)?.fields.find((candidate) => candidate.id === id)?.text;
}

async function text() {
  const editor = host.composites().at(-1)!.layout.children[0] as { buffer: ExtensionBuffer };
  return (await editor.buffer.snapshot()).text;
}

test("a folder's glob is its decoded path below the root, and the root's is empty", () => {
  assert.equal(folderGlob(ROOT, `${ROOT}/src/my%20app`), "src/my app/**");
  assert.equal(folderGlob(ROOT, ROOT), "");
});

test("a folder opens an empty search of its root, the files field kept to it", async () => {
  await findIn({ uri: `${ROOT}/src/app`, kind: "folder" });
  assert.equal(field("query"), "");
  assert.equal(field("files"), "src/app/**");
  assert.deepEqual(host.editorBars().focus, { bar: RESULTS_BAR, field: "query" });
  // Only the folder's root is searched, so the other root's src/app is not.
  await typeInResults("query", "main");
  assert.equal(await text(), "src/app/main.rs\n  1: fn main() {}\n");
});

test("a root opens an empty search of it with no files filter", async () => {
  await findIn({ uri: OTHER, kind: "root" });
  assert.equal(field("files"), "");
  await typeInResults("query", "main");
  assert.equal(await text(), "src/app/main.rs\n  1: fn main() {}\n");
});

test("a file, or a folder outside the roots, makes the command unavailable", async () => {
  assert.equal(await findIn({ uri: `${ROOT}/src/lib.rs`, kind: "file" }), "unavailable");
  assert.equal(await findIn({ uri: "file:///elsewhere", kind: "folder" }), "unavailable");
  assert.equal(host.composites().length, 0);
});

test("the folder menu offers it", () => {
  const item = host.menuItems("resource").find((candidate) => candidate.command === FIND_IN_FOLDER_COMMAND);
  assert.deepEqual(item?.when, ["!resource:file"]);
});
