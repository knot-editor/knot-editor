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
const read = (key: "editor.tabSize" | "editor.indentSize" | "editor.softWrap", path: string, language = "plaintext") =>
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

test("editing a file replaces its values and keeps nearer files winning", async () => {
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 8, "editor.softWrap": true }');
  host.seedFile("file:///work/app/.knot/settings.json", '{ "editor.tabSize": 2 }');
  host.addDocument({ uri: "file:///work/app/main.rs" });
  host.addDocument({ uri: "file:///work/lib.rs" });
  await start();
  await settle();
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 6 }');
  await settle();
  assert.equal(await read("editor.tabSize", "/work/lib.rs"), 6);
  assert.equal(await read("editor.softWrap", "/work/lib.rs"), false);
  assert.equal(await read("editor.tabSize", "/work/app/main.rs"), 2);
});

test("deleting a file takes its values back", async () => {
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 8 }');
  host.seedFile("file:///work/app/.knot/settings.json", '{ "editor.tabSize": 2 }');
  host.addDocument({ uri: "file:///work/app/main.rs" });
  await start();
  await settle();
  host.removeFile("file:///work/app/.knot/settings.json");
  await settle();
  assert.equal(await read("editor.tabSize", "/work/app/main.rs"), 8);
  host.removeFile("file:///work/.knot/settings.json");
  await settle();
  assert.equal(await read("editor.tabSize", "/work/app/main.rs"), 4);
});

test("a file created above an open document applies, below nearer files", async () => {
  host.seedFile("file:///work/app/.knot/settings.json", '{ "editor.tabSize": 2 }');
  host.addDocument({ uri: "file:///work/app/main.rs" });
  host.addDocument({ uri: "file:///work/lib.rs" });
  await start();
  await settle();
  // Creating the `.knot` folder is what the watch of `/work` reports.
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 8, "editor.softWrap": true }');
  host.notifyWatchers("file:///work", ["file:///work/.knot"]);
  await settle();
  assert.equal(await read("editor.tabSize", "/work/lib.rs"), 8);
  assert.equal(await read("editor.tabSize", "/work/app/main.rs"), 2);
  assert.equal(await read("editor.softWrap", "/work/app/main.rs"), true);
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 3 }');
  await settle();
  assert.equal(await read("editor.tabSize", "/work/lib.rs"), 3);
});

test("a fixed file applies after a reported one", async () => {
  host.seedFile("file:///work/.knot/settings.json", "{ nope");
  host.addDocument({ uri: "file:///work/a.txt" });
  await start();
  await settle();
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.tabSize": 2 }');
  await settle();
  assert.equal(await read("editor.tabSize", "/work/a.txt"), 2);
  assert.equal(host.notices().length, 1);
});

test("documents without a file are left alone", async () => {
  host.addDocument({});
  await start();
  await settle();
  assert.deepEqual(host.notices(), []);
});

test("a nearer .editorconfig beats a farther one", async () => {
  host.seedFile("file:///work/.editorconfig", "[*]\nindent_size = 8\ninsert_final_newline = true\n");
  host.seedFile("file:///work/app/.editorconfig", "[*.rs]\nindent_size = 2\n");
  host.addDocument({ uri: "file:///work/app/src/main.rs" });
  host.addDocument({ uri: "file:///work/lib.rs" });
  await start();
  await settle();
  assert.equal(await read("editor.indentSize", "/work/app/src/main.rs"), 2);
  assert.equal(await settings.get("files.insertFinalNewline", { path: "/work/app/src/main.rs", language: "plaintext" }), true);
  assert.equal(await read("editor.indentSize", "/work/lib.rs"), 8);
});

test(".knot/settings.json beats .editorconfig in the same folder", async () => {
  host.seedFile("file:///work/.editorconfig", "[*]\nindent_size = 8\n");
  host.seedFile("file:///work/.knot/settings.json", '{ "editor.indentSize": 3 }');
  host.addDocument({ uri: "file:///work/a.rs" });
  await start();
  await settle();
  assert.equal(await read("editor.indentSize", "/work/a.rs"), 3);
});

test("an editorconfig indentation turns detection off for its documents", async () => {
  host.seedFile("file:///work/.editorconfig", "[*.md]\nindent_style = tab\nindent_size = 2\n");
  host.addDocument({ uri: "file:///work/a.md" });
  await start();
  await settle();
  const scope = { path: "/work/a.md", language: "plaintext" };
  assert.equal(await settings.get("editor.indentSize", scope), 2);
  assert.equal(await settings.get("editor.insertSpaces", scope), false);
  assert.equal(await settings.get("editor.detectIndentation", scope), false);
  assert.equal(await settings.get("editor.detectIndentation", { path: "/work/a.rs", language: "plaintext" }), true);
});

test("editing or deleting .editorconfig reloads it", async () => {
  host.seedFile("file:///work/.editorconfig", "[*]\nindent_size = 8\n");
  host.addDocument({ uri: "file:///work/a.rs" });
  await start();
  await settle();
  assert.equal(await read("editor.indentSize", "/work/a.rs"), 8);
  host.seedFile("file:///work/.editorconfig", "[*]\nindent_size = 6\n");
  await settle();
  assert.equal(await read("editor.indentSize", "/work/a.rs"), 6);
  host.removeFile("file:///work/.editorconfig");
  await settle();
  assert.equal(await read("editor.indentSize", "/work/a.rs"), "tabSize");
  host.seedFile("file:///work/.editorconfig", "[*]\nindent_size = 5\n");
  await settle();
  assert.equal(await read("editor.indentSize", "/work/a.rs"), 5);
});

test("Windows drive paths stop at the drive root and never touch file:///", async () => {
  host.seedFile("file:///.editorconfig", "[*]\nindent_size = 9\n");
  host.seedFile("file:///.knot/settings.json", '{ "editor.tabSize": 9 }');
  host.seedFile("file:///C:/.editorconfig", "[*]\nindent_size = 6\n");
  host.addDocument({ uri: "file:///C:/work/app/src/main.rs" });
  await start();
  await settle();
  assert.equal(await read("editor.indentSize", "/C:/work/app/src/main.rs"), 6);
  assert.equal(await read("editor.tabSize", "/C:/work/app/src/main.rs"), 4);
  assert.deepEqual(host.notices(), []);
  const watched = host.watchedUris();
  assert.ok(!watched.includes("file://"));
  assert.ok(!watched.includes("file:///"));
  assert.ok(!watched.includes("file:///.knot"));
  assert.ok(watched.includes("file:///C:"));
  host.seedFile("file:///C:/.editorconfig", "[*]\nindent_size = 3\n");
  host.notifyWatchers("file:///C:", ["file:///C:/.editorconfig"]);
  await settle();
  assert.equal(await read("editor.indentSize", "/C:/work/app/src/main.rs"), 3);
});
