import assert from "node:assert/strict";
import { test } from "node:test";
import { chainLabel, followChain, type ChainEntry } from "../src/compact.js";
import { nameOf, parentOf, trimmed } from "../src/uri.js";

const ROOT = "file:///work";

// A tree of folders (names ending in "/") and files, as a folder's entries.
function lister(paths: readonly string[]) {
  const listed: string[] = [];
  const children = async (uri: string): Promise<ChainEntry[]> => {
    listed.push(uri);
    const prefix = `${uri}/`;
    const names = new Set<string>();
    for (const path of paths) {
      const full = `${ROOT}/${path}`;
      if (!full.startsWith(prefix)) continue;
      const rest = full.slice(prefix.length);
      const slash = rest.indexOf("/");
      names.add(slash === -1 ? rest : rest.slice(0, slash + 1));
    }
    return [...names].map((name) => ({
      uri: `${prefix}${name.replace(/\/$/, "")}`,
      name: name.replace(/\/$/, ""),
      folder: name.endsWith("/"),
    }));
  };
  return { children, listed };
}

const folder = (path: string): ChainEntry => ({ uri: `${ROOT}/${path}`, name: nameOf(path), folder: true });

test("a chain ends where a folder branches", async () => {
  const { children } = lister(["src/main/java/a.java", "src/main/java/b.java", "src/main/res/x.png"]);
  const chain = await followChain(folder("src"), children);
  assert.deepEqual(chain.folders.map((entry) => entry.uri), [`${ROOT}/src`, `${ROOT}/src/main`]);
  assert.equal(chain.deepest.uri, `${ROOT}/src/main`);
  assert.equal(chain.label, "src/main");
});

test("a chain ends before a folder's only file", async () => {
  const { children } = lister(["src/main/java/com/Main.java"]);
  const chain = await followChain(folder("src"), children);
  assert.equal(chain.label, "src/main/java/com");
  assert.equal(chain.deepest.uri, `${ROOT}/src/main/java/com`);
});

test("a chain ends at an empty folder", async () => {
  const { children, listed } = lister(["a/b/c/"]);
  const chain = await followChain(folder("a"), children);
  assert.equal(chain.label, "a/b/c");
  assert.deepEqual(listed, [`${ROOT}/a`, `${ROOT}/a/b`, `${ROOT}/a/b/c`]);
});

test("a folder the view does not expand ends a chain", async () => {
  const children = async (uri: string): Promise<ChainEntry[]> =>
    uri === `${ROOT}/a` ? [{ uri: `${ROOT}/a/ignored`, name: "ignored", folder: false }] : [];
  const chain = await followChain(folder("a"), children);
  assert.equal(chain.label, "a");
});

test("a chain starts at the folder it follows, so its parent never joins", async () => {
  const { children } = lister(["only/inner/file.txt"]);
  const chain = await followChain(folder("only"), children);
  assert.equal(chain.folders[0]!.uri, `${ROOT}/only`);
  assert.equal(chain.label, "only/inner");
});

test("a single folder is a chain of one", async () => {
  const { children } = lister(["src/a.ts", "src/b.ts"]);
  const chain = await followChain(folder("src"), children);
  assert.equal(chain.label, "src");
  assert.equal(chain.folders.length, 1);
});

test("labels join decoded names with slashes", () => {
  assert.equal(chainLabel([folder("my%20dir"), folder("my%20dir/n")]), "my dir/n");
  assert.equal(chainLabel([folder("a")]), "a");
});

test("URI helpers trim, take the parent, and decode the name", () => {
  assert.equal(trimmed(`${ROOT}/a//`), `${ROOT}/a`);
  assert.equal(parentOf(`${ROOT}/a/b/`), `${ROOT}/a`);
  assert.equal(nameOf(`${ROOT}/a%20b/`), "a b");
  assert.equal(nameOf(`${ROOT}/bad%zz`), "bad%zz");
});
