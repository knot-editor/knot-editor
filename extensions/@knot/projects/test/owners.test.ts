import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { projects } from "../src/contract.js";
import { ownersOf, type Project, type Registry } from "../src/registry.js";
import { startLaunched } from "./support.js";

beforeEach(() => host.reset());

function project(id: string, name: string, roots: string[], lastOpenedAt: number | null = 1): Project {
  return { id, name, roots, color: 0, createdAt: 1, lastOpenedAt };
}

function registry(...list: Project[]): Registry {
  return { schema: 2, projects: list, recentProjectId: null };
}

const ids = (owners: ReturnType<typeof ownersOf>) => owners.map((owner) => owner?.id ?? null);

test("the deepest root containing the file owns it", () => {
  const all = registry(project("a", "Alpha", ["file:///src/"]), project("b", "Beta", ["file:///src/beta/"]));
  assert.deepEqual(ids(ownersOf(all, ["file:///src/x.ts", "file:///src/beta/y.ts"])), ["a", "b"]);
});

test("a root does not own a sibling folder sharing its prefix", () => {
  const all = registry(project("a", "Alpha", ["file:///src/alpha"]));
  assert.deepEqual(ids(ownersOf(all, ["file:///src/alpha2/x.ts", "file:///src/alpha/x.ts"])), [null, "a"]);
});

test("equal roots go to the most recently opened project", () => {
  const all = registry(
    project("old", "Old", ["file:///src/"], 1),
    project("new", "New", ["file:///src/", "file:///other/"], 5),
    project("never", "Never", ["file:///src/"], null),
  );
  assert.deepEqual(ids(ownersOf(all, ["file:///src/x.ts"])), ["new"]);
});

test("a file under no root has no owner, and the batch keeps its order", () => {
  const all = registry(project("a", "Alpha", ["file:///src/"]));
  assert.deepEqual(ids(ownersOf(all, ["file:///elsewhere/x", "file:///src/x", "file:///elsewhere/y"])), [null, "a", null]);
});

test("the owner carries the project's name and badge", () => {
  const [owner] = ownersOf(registry(project("a", "My App", ["file:///src/"])), ["file:///src/x"]);
  assert.deepEqual(owner, { id: "a", name: "My App", badge: { text: "MA", color: "project.color0" } });
});

test("a project whose roots are missing still owns its files", async () => {
  const served = await projects.serve({ owners: (uris) => ownersOf(registry(project("a", "Alpha", ["file:///gone/"])), uris) });
  const [owner] = await (await projects.client()).owners(["file:///gone/x.ts"]);
  assert.equal(owner?.id, "a");
  await served[Symbol.asyncDispose]();
});

test("another package serving the contract replaces the provider", async () => {
  await startLaunched();
  await projects.serve({ owners: () => [{ id: "z", name: "Zed", badge: { text: "ZE", color: "project.color1" } }] });
  const [owner] = await (await projects.client()).owners(["file:///any"]);
  assert.equal(owner?.id, "z");
});
