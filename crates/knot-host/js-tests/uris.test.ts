import assert from "node:assert/strict";
import { test } from "node:test";
import { uris } from "../src/js/bootstrap/uris.js";

test("trim drops trailing slashes and keeps a root's own", () => {
  const cases = {
    "file:///work/": "file:///work",
    "file:///work//": "file:///work",
    "file:///work": "file:///work",
    "file:///": "file:///",
    "file:///C:/": "file:///C:/",
    "file:///C:": "file:///C:/",
    "mem://w/a/": "mem://w/a",
    "mem://w": "mem://w/",
    "mem://w/a/?q=/#f/": "mem://w/a",
  };
  for (const [uri, expected] of Object.entries(cases)) assert.equal(uris.trim(uri), expected, uri);
});

test("parent is the holding directory, and null for a root", () => {
  const cases = {
    "file:///work/src/a.rs": "file:///work/src",
    "file:///work/src/": "file:///work",
    "file:///a.txt": "file:///",
    "file:///": null,
    "file:///C:/a.txt": "file:///C:/",
    "file:///C:/": null,
    "mem://w/a": "mem://w/",
    "mem://w": null,
    "mem://w/a/b?q=/c/d": "mem://w/a",
  };
  for (const [uri, expected] of Object.entries(cases)) assert.equal(uris.parent(uri), expected, uri);
});

test("name is the decoded last segment, empty at a root", () => {
  const cases = {
    "file:///work/my%20app/": "my app",
    "file:///caf%C3%A9.txt": "café.txt",
    "file:///": "",
    "file:///C:/": "C:",
    "mem://w": "",
    "mem://w/a?q=/b": "a",
  };
  for (const [uri, expected] of Object.entries(cases)) assert.equal(uris.name(uri), expected, uri);
});

test("a malformed escape keeps its text and leaves the others decoded", () => {
  assert.equal(uris.name("mem://w/50%/a%20b%zz%FF"), "a b%zz%FF");
  assert.equal(uris.path("mem://w/50%/a%20b"), "/50%/a b");
  assert.equal(uris.relative("mem://w/", "mem://w/50%/a%20b"), "50%/a b");
});

test("path is the decoded path, which starts at the letter on a drive", () => {
  const cases = {
    "file:///work/a%20b.txt": "/work/a b.txt",
    "file:///work/": "/work",
    "file:///": "/",
    "file:///C:/work/": "C:/work",
    "file:///C:/": "C:/",
    "mem://w/a": "/a",
  };
  for (const [uri, expected] of Object.entries(cases)) assert.equal(uris.path(uri), expected, uri);
});

test("join encodes each name as the host does", () => {
  assert.equal(uris.join("file:///work/", "a b", "c.txt"), "file:///work/a%20b/c.txt");
  assert.equal(uris.join("file:///", "a"), "file:///a");
  assert.equal(uris.join("file:///C:/", "a"), "file:///C:/a");
  assert.equal(uris.join("file:///work"), "file:///work");
  assert.equal(uris.join("file:///"), "file:///");
  assert.equal(uris.join("file:///w", "a/b"), "file:///w/a%2Fb");
  assert.equal(uris.join("file:///w", ..."a//b/".split("/")), "file:///w/a/b");
  assert.equal(uris.join("file:///", ""), "file:///");
  for (const name of ["+page@2.svelte", "a&b=c;d,e$f.txt", "[id]|x:y.ts", "100% #1?.md", "é^`{}<>\"\\.md", "!~*'().md"]) {
    const uri = uris.join("file:///w", name);
    assert.equal(uri, new URL(uri).href, name);
    assert.equal(uris.name(uri), name);
  }
  assert.equal(uris.join("file:///w", "+page@2.svelte"), "file:///w/+page@2.svelte");
  assert.equal(uris.join("file:///w", "[id]|x:y.ts"), "file:///w/[id]|x:y.ts");
});

test("contains and relative compare whole segments", () => {
  const cases: [string, string, string | null][] = [
    ["file:///work", "file:///work/src/a%20b.rs", "src/a b.rs"],
    ["file:///work/", "file:///work/src/", "src"],
    ["file:///work/", "file:///work", ""],
    ["file:///work", "file:///workshop/a", null],
    ["file:///work/src", "file:///work", null],
    ["file:///", "file:///work/a", "work/a"],
    ["file:///", "file:///", ""],
    ["file:///C:/", "file:///C:/a", "a"],
    ["file:///C:/", "file:///D:/a", null],
    ["mem://w/", "mem://w/a", "a"],
    ["mem://w", "mem://v/a", null],
    ["mem://w", "file:///a", null],
  ];
  for (const [root, uri, expected] of cases) {
    assert.equal(uris.relative(root, uri), expected, `${uri} below ${root}`);
    assert.equal(uris.contains(root, uri), expected !== null, `${uri} in ${root}`);
  }
});
