import assert from "node:assert/strict";
import { test } from "node:test";
import type { Backend } from "../src/contract.js";
import { createDiscovery } from "../src/repositories.js";

const ROOT = "file:///work";
const INNER = `${ROOT}/inner`;

/** A backend with the repositories `roots`, which records what it is asked. */
function backend(id: string, roots: string[]) {
  const asked: string[] = [];
  const inside = (file: string, root: string) => file === root || file.startsWith(`${root}/`);
  const served = {
    id,
    repositories: async (root: string) => {
      asked.push(`covering ${root}`);
      return roots.filter((repository) => inside(repository, root) || inside(root, repository));
    },
    repositoryOf: async (directory: string) => {
      asked.push(`of ${directory}`);
      return roots.find((repository) => inside(directory, repository)) ?? null;
    },
  } as unknown as Backend;
  return { served, asked, roots };
}

test("the deepest repository wins, whichever backend has it", async () => {
  const outer = backend("outer", [ROOT]);
  const nested = backend("nested", [INNER]);
  const { find } = createDiscovery(() => [outer.served, nested.served]);
  assert.deepEqual(await find(`${INNER}/c.txt`, [ROOT]), { backend: "nested", root: INNER });
  assert.deepEqual(await find(`${ROOT}/b.txt`, [ROOT]), { backend: "outer", root: ROOT });
  assert.deepEqual(await find(`${ROOT}/inner.txt`, [ROOT]), { backend: "outer", root: ROOT });
});

test("the backend registered first wins a repository both have", async () => {
  const { find } = createDiscovery(() => [backend("first", [ROOT]).served, backend("second", [ROOT]).served]);
  assert.deepEqual(await find(`${ROOT}/a.txt`, [ROOT]), { backend: "first", root: ROOT });
});

test("a file outside every root is looked up from its own directory only", async () => {
  const one = backend("one", ["file:///elsewhere"]);
  const { find } = createDiscovery(() => [one.served]);
  assert.deepEqual(await find("file:///elsewhere/b.txt", []), { backend: "one", root: "file:///elsewhere" });
  assert.equal(await find("file:///nowhere/deep/b.txt", []), null);
  assert.deepEqual(one.asked, ["of file:///elsewhere", "of file:///nowhere/deep"]);
});

test("a backend is asked again only once its answers are forgotten", async () => {
  const one = backend("one", [ROOT]);
  const two = backend("two", []);
  const discovery = createDiscovery(() => [one.served, two.served]);
  const file = `${INNER}/c.txt`;
  await discovery.find(file, [ROOT]);
  one.roots.push(INNER);
  assert.deepEqual(await discovery.find(file, [ROOT]), { backend: "one", root: ROOT });
  assert.deepEqual([one.asked.length, two.asked.length], [1, 1]);

  discovery.invalidate("one");
  assert.deepEqual(await discovery.find(file, [ROOT]), { backend: "one", root: INNER });
  assert.deepEqual([one.asked.length, two.asked.length], [2, 1]);

  one.roots.pop();
  discovery.invalidate("one");
  assert.deepEqual(await discovery.find(file, [ROOT]), { backend: "one", root: ROOT });
});
