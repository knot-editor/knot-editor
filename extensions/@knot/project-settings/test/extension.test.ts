import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { settings } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";

beforeEach(() => host.reset());

const settle = async () => {
  for (let turn = 0; turn < 10; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

/** The value a document at `path` reads, in `language`. */
const read = (key: "editor.tabSize" | "editor.softWrap", path: string, language = "plaintext") =>
  settings.get(key, { path, language });

test("a file applies to the documents below its folder and not to others", async () => {
  host.seedFile("file:///work/app/.knot/settings.json", '{ "editor.tabSize": 2 }');
  host.addDocument({ uri: "file:///work/app/src/main.rs" });
  await start();
  await settle();
  assert.equal(await read("editor.tabSize", "/work/app/src/main.rs"), 2);
  assert.equal(await read("editor.tabSize", "/work/other/main.rs"), 4);
});

test("the nearest file wins whatever order documents open in", async () => {
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 8, "editor.softWrap": true }');
  host.seedFile("file:///work/app/.knot/settings.json", '{ "editor.tabSize": 2 }');
  host.addDocument({ uri: "file:///work/app/src/main.rs" });
  host.addDocument({ uri: "file:///work/lib.rs" });
  await start();
  await settle();
  assert.equal(await read("editor.tabSize", "/work/app/src/main.rs"), 2);
  assert.equal(await read("editor.softWrap", "/work/app/src/main.rs"), true);
  assert.equal(await read("editor.tabSize", "/work/lib.rs"), 8);
});

test("a language section beats the folder's own value", async () => {
  host.seedFile(
    "file:///work/.knot/settings.json",
    '{ "editor.tabSize": 4, "languages": { "rust": { "editor.tabSize": 2 } } }',
  );
  host.addDocument({ uri: "file:///work/a.rs", language: "rust" });
  await start();
  await settle();
  assert.equal(await read("editor.tabSize", "/work/a.rs", "rust"), 2);
  assert.equal(await read("editor.tabSize", "/work/a.py", "python"), 4);
});

test("a bad value is reported and the others still apply", async () => {
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": "wide", "editor.softWrap": true }');
  host.addDocument({ uri: "file:///work/a.txt" });
  await start();
  await settle();
  assert.equal(await read("editor.softWrap", "/work/a.txt"), true);
  assert.equal(await read("editor.tabSize", "/work/a.txt"), 4);
  assert.equal(host.notices().length, 1);
  assert.match(host.notices()[0]!.message, /\/work\/\.knot\/settings\.json: editor\.tabSize/);
});

test("invalid JSON is reported once however many documents open", async () => {
  host.seedFile("file:///work/.knot/settings.json", "{ nope");
  host.addDocument({ uri: "file:///work/a.txt" });
  host.addDocument({ uri: "file:///work/b.txt" });
  await start();
  await settle();
  assert.equal(host.notices().length, 1);
  assert.match(host.notices()[0]!.message, /invalid JSON/);
});

test("documents without a file are left alone", async () => {
  host.addDocument({});
  await start();
  await settle();
  assert.deepEqual(host.notices(), []);
});
