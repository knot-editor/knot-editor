import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { files } from "knot";
import * as host from "knot/testing";

beforeEach(() => host.reset());

test("seeded files can be read, listed, and statted", async () => {
  host.seedFile("file:///p/a.txt", "﻿alpha");
  host.seedFile("file:///p/src/lib.rs", "fn main() {}");

  assert.equal(await files.readText("file:///p/a.txt"), "alpha");
  assert.deepEqual(
    [...(await files.list("file:///p"))].sort((a, b) => a.name.localeCompare(b.name)),
    [
      { uri: "file:///p/a.txt", name: "a.txt", kind: "file", ignored: false },
      { uri: "file:///p/src", name: "src", kind: "directory", ignored: false },
    ],
  );
  assert.deepEqual(await files.stat("file:///p/src"), { kind: "directory", version: null });
  assert.equal(await files.stat("file:///p/missing"), null);
});

test("a file's version changes when it is written and survives a rename", async () => {
  host.seedFile("file:///p/a.txt", "alpha");
  const version = async (uri: string) => (await files.stat(uri))!.version;
  const before = await version("file:///p/a.txt");
  assert.equal(typeof before, "string");
  assert.equal(await version("file:///p/a.txt"), before);
  await files.writeText("file:///p/a.txt", "alpha");
  const after = await version("file:///p/a.txt");
  assert.notEqual(after, before);
  await files.rename("file:///p/a.txt", "file:///p/b.txt");
  assert.equal(await version("file:///p/b.txt"), after);
});

test("wrong kinds and missing resources reject with host error codes", async () => {
  host.seedFile("file:///p/a.txt", "alpha");
  await assert.rejects(files.readText("file:///p/missing"), { code: "ResourceNotFound" });
  await assert.rejects(files.readText("file:///p"), { code: "ResourceWrongKind" });
  await assert.rejects(files.list("file:///p/a.txt"), { code: "ResourceWrongKind" });
  await assert.rejects(files.stat("nonsense"), { code: "InvalidUri" });
});

test("creating makes missing parents and refuses to overwrite", async () => {
  assert.equal(await files.createFile("file:///p/a/b/c.txt"), "file:///p/a/b/c.txt");
  assert.equal(await files.readText("file:///p/a/b/c.txt"), "");
  assert.deepEqual(await files.stat("file:///p/a/b"), { kind: "directory", version: null });
  assert.equal(await files.createDirectory("file:///p/empty/inner"), "file:///p/empty/inner");
  assert.deepEqual(await files.stat("file:///p/empty"), { kind: "directory", version: null });

  await assert.rejects(files.createFile("file:///p/a/b/c.txt"), { code: "ResourceAlreadyExists" });
  await assert.rejects(files.createFile("file:///p/a"), { code: "ResourceAlreadyExists" });
  await assert.rejects(files.createDirectory("file:///p/empty"), { code: "ResourceAlreadyExists" });
  await assert.rejects(files.createFile("file:///p/a/b/c.txt/d"), { code: "ResourceWrongKind" });
  await assert.rejects(files.createFile("nonsense"), { code: "InvalidUri" });
});

test("renaming moves a tree, creates parents, and refuses to overwrite", async () => {
  host.seedFile("file:///p/src/a.txt", "a");
  host.seedFile("file:///p/src/sub/b.txt", "b");
  host.seedFile("file:///p/taken.txt", "t");

  assert.equal(await files.rename("file:///p/src", "file:///p/out/dst"), "file:///p/out/dst");
  assert.equal(await files.readText("file:///p/out/dst/sub/b.txt"), "b");
  assert.equal(await files.stat("file:///p/src"), null);

  await assert.rejects(files.rename("file:///p/missing", "file:///p/x"), { code: "ResourceNotFound" });
  await assert.rejects(files.rename("file:///p/out", "file:///p/taken.txt"), { code: "ResourceAlreadyExists" });
});

test("copying duplicates a tree, creates parents, and refuses to overwrite", async () => {
  host.seedFile("file:///p/src/a.txt", "a");
  host.seedFile("file:///p/src/sub/b.txt", "b");
  host.seedFile("file:///p/taken.txt", "t");

  assert.equal(await files.copy("file:///p/src", "file:///p/out/dst"), "file:///p/out/dst");
  assert.equal(await files.readText("file:///p/out/dst/sub/b.txt"), "b");
  assert.equal(await files.readText("file:///p/src/sub/b.txt"), "b");

  await assert.rejects(files.copy("file:///p/missing", "file:///p/x"), { code: "ResourceNotFound" });
  await assert.rejects(files.copy("file:///p/src", "file:///p/taken.txt"), { code: "ResourceAlreadyExists" });
});

test("revealing records the resource shown in the file manager", async () => {
  await files.reveal("file:///p/src/a.txt");
  assert.deepEqual(host.revealed(), ["file:///p/src/a.txt"]);
});

test("an empty search lists every file in path order, up to the limit", async () => {
  host.seedFile("file:///a/src/main.rs", "");
  host.seedFile("file:///a/docs/notes.md", "");
  host.seedFile("file:///b/lib.rs", "");
  const all = await files.search(["file:///a", "file:///b"], "");
  assert.deepEqual(
    all.results.map((hit) => `${hit.directory}:${hit.path}`),
    ["file:///a:docs/notes.md", "file:///a:src/main.rs", "file:///b:lib.rs"],
  );
  assert.equal(all.more, false);
  const limited = await files.search("file:///a", "", { limit: 1 });
  assert.deepEqual([limited.results.length, limited.more], [1, true]);
});

test("deleting removes a tree", async () => {
  host.seedFile("file:///p/dir/a.txt", "a");
  await files.delete("file:///p/dir", { permanent: true });
  assert.equal(await files.stat("file:///p/dir"), null);
  await assert.rejects(files.delete("file:///p/dir"), { code: "ResourceNotFound" });
});

test("a watch hears what notifyWatchers reports until it is disposed", async () => {
  host.seedFile("file:///p/a.txt", "a");
  const seen: string[][] = [];
  const watch = await files.watch("file:///p", (uris) => void seen.push([...uris]));
  assert.deepEqual(host.watchedUris(), ["file:///p"]);
  host.notifyWatchers("file:///p", ["file:///p/a.txt"]);
  await watch[Symbol.asyncDispose]();
  host.notifyWatchers("file:///p", ["file:///p/a.txt"]);
  assert.deepEqual(seen, [["file:///p/a.txt"]]);
  await assert.rejects(files.watch("file:///p/missing", () => {}), { code: "ResourceNotFound" });
});
