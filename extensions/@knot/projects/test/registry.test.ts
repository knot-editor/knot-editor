import assert from "node:assert/strict";
import { test } from "node:test";
import type { JsonValue } from "knot";
import {
  colorOf,
  defaultColor,
  displayName,
  initials,
  recolored,
  emptyRegistry,
  ownersOf,
  projectWithRoots,
  registryFromJson,
  renamed,
  rootsLabel,
  rootsPath,
  sameRoots,
  selected,
  suggestedName,
  withProject,
  withoutProject,
  type Project,
} from "../src/registry.js";

function project(id: string, name: string | null, roots: string[]): Project {
  return { id, name, roots, color: null, createdAt: null, lastOpenedAt: null };
}

const alpha = project("a", "Alpha", ["file:///alpha/"]);
const beta = project("b", " Beta ", ["file:///beta/", "file:///shared/"]);
const registry = { ...emptyRegistry(), projects: [alpha, beta], recentProjectId: "b" };

test("parses a stored registry and defaults optional fields", () => {
  const parsed = registryFromJson({
    schema: 2,
    projects: [{ id: "a", name: "Alpha", roots: ["file:///alpha/", 3], createdAt: "x" }],
    recentProjectId: 7,
  });
  assert.deepEqual(parsed, {
    schema: 2,
    projects: [{ id: "a", name: "Alpha", roots: ["file:///alpha/"], color: null, createdAt: null, lastOpenedAt: null }],
    recentProjectId: null,
  });
});

test("rejects unsupported schemas, shapes, and entries", () => {
  assert.throws(() => registryFromJson([]), /not an object/);
  assert.throws(() => registryFromJson({ schema: 1, projects: [] }), /unsupported projects record schema: 1/);
  assert.throws(() => registryFromJson({ schema: 2, projects: [{ id: "", name: "x", roots: [] }] }), /invalid entry/);
});

test("a stored name may be null, but not empty", () => {
  const stored = (name: JsonValue) => ({ schema: 2, projects: [{ id: "a", name, roots: [] }] });
  assert.equal(registryFromJson(stored(null)).projects[0]?.name, null);
  assert.throws(() => registryFromJson(stored("")), /invalid entry/);
  assert.throws(() => registryFromJson({ schema: 2, projects: [{ id: "a", roots: [] }] }), /invalid entry/);
});

test("display names fall back to the roots, and names need not be unique", () => {
  assert.equal(displayName(alpha), "Alpha");
  assert.equal(displayName(project("u", null, ["file:///src/app/"])), "app");
  assert.equal(displayName(project("m", null, ["file:///src/app/", "file:///src/lib/"])), "app +1");
  assert.equal(displayName(project("e", null, [])), "Empty project");
  const twins = withProject(registry, project("t", "Alpha", ["file:///other/"]));
  assert.equal(twins.projects.filter((candidate) => candidate.name === "Alpha").length, 2);
});

test("root paths tell apart folders with one name", () => {
  assert.equal(rootsPath(project("u", null, ["file:///src/my%20app/", "file:///lib/"])), "/src/my app, /lib");
});

test("a home directory shows as a tilde", () => {
  assert.equal(rootsPath(project("u", null, ["file:///Users/me/src/app/", "file:///home/me/"])), "~/src/app, ~");
});

test("renaming sets an explicit name and null restores the inferred one", () => {
  const named = renamed(registry, "a", "Mine");
  assert.equal(displayName(named.projects[0]!), "Mine");
  assert.equal(displayName(renamed(named, "a", null).projects[0]!), "alpha");
});

test("root sets match regardless of order, and an empty set matches nothing", () => {
  assert.equal(sameRoots(["x", "y"], ["y", "x"]), true);
  assert.equal(sameRoots(["x"], ["x", "y"]), false);
  assert.equal(projectWithRoots(registry, ["file:///shared/", "file:///beta/"]), beta);
  assert.equal(projectWithRoots(registry, ["file:///beta/"]), null);
  assert.equal(projectWithRoots({ ...registry, projects: [project("e", "Empty", [])] }, []), null);
});

test("suggested names decode the last path segment", () => {
  assert.equal(suggestedName("file:///src/my%20app/"), "my app");
  assert.equal(suggestedName("file:///src/bad%E0/"), "bad%E0");
  assert.equal(suggestedName("file:///"), "/");
});

test("the filesystem root is a project that owns what no deeper one does", () => {
  const top = project("t", null, ["file:///"]);
  assert.equal(displayName(top), "/");
  assert.equal(rootsPath(top), "/");
  const owners = ownersOf({ ...registry, projects: [top, alpha] }, [`${alpha.roots[0]}a.txt`, "file:///etc/hosts"]);
  assert.deepEqual(owners.map((owner) => owner?.id), [alpha.id, "t"]);
});

test("root labels name the first root and count the rest", () => {
  assert.equal(rootsLabel(alpha), "alpha");
  assert.equal(rootsLabel(beta), "beta +1");
  assert.equal(rootsLabel(project("e", "Empty", [])), null);
});

test("record updates keep the recent selection consistent", () => {
  const gamma = project("g", "Gamma", ["file:///gamma/"]);
  assert.equal(withProject(registry, gamma).recentProjectId, "g");
  assert.equal(withoutProject(registry, "b").recentProjectId, null);
  assert.equal(withoutProject(registry, "a").recentProjectId, "b");
  const next = selected(registry, "a", 42);
  assert.equal(next.recentProjectId, "a");
  assert.equal(next.projects[0]?.lastOpenedAt, 42);
  assert.equal(next.projects[1]?.lastOpenedAt, null);
});

test("initials come from the first letters of the first two words, or the first two letters", () => {
  assert.equal(initials("Knot"), "KN");
  assert.equal(initials("my-cool_app"), "MC");
  assert.equal(initials("web.client.js"), "WC");
  assert.equal(initials("  spaced   out "), "SO");
  assert.equal(initials("x"), "X");
  assert.equal(initials("éclair"), "ÉC");
});

test("a project without a color gets a stable one from its ID, and an explicit one wins", () => {
  assert.equal(defaultColor("p-1"), defaultColor("p-1"));
  assert.ok(Array.from({ length: 50 }, (_, index) => defaultColor(`p-${index}`)).every((color) => color >= 0 && color < 10));
  assert.ok(new Set(Array.from({ length: 50 }, (_, index) => defaultColor(`p-${index}`))).size > 4);
  assert.equal(colorOf({ ...alpha, color: 4 }), 4);
  assert.equal(colorOf(alpha), defaultColor("a"));
  assert.equal(registryFromJson({ schema: 2, projects: [{ id: "a", name: null, roots: [], color: 12 }] }).projects[0]?.color, null);
  assert.equal(registryFromJson({ schema: 2, projects: [{ id: "a", name: null, roots: [], color: 3 }] }).projects[0]?.color, 3);
  assert.equal(recolored(registry, "a", 6).projects[0]?.color, 6);
});
