import assert from "node:assert/strict";
import { test } from "node:test";
import type { WindowTarget } from "knot";
import { OPEN_FOLDER, colorRows, projectRows } from "../src/picker.js";
import { emptyRegistry, type Project } from "../src/registry.js";

function project(id: string, name: string, lastOpenedAt: number | null): Project {
  return { id, name, roots: [`file:///src/${name}/`], color: null, createdAt: null, lastOpenedAt };
}

const w1 = "w1" as unknown as WindowTarget;
const w2 = "w2" as unknown as WindowTarget;
const w3 = "w3" as unknown as WindowTarget;
const registry = {
  ...emptyRegistry(),
  projects: [project("a", "Alpha", 5), project("b", "Beta", 9), project("c", "Gamma", null), project("d", "Delta", 7)],
};

test("projects with a window come first in window order, then the others by recency", () => {
  const rows = projectRows({
    registry,
    bindings: new Map([[w1, "c"], [w2, "a"], [w3, "c"]]),
    windows: [w1, w2, w3],
    origin: w2,
    missing: new Set(),
  });
  assert.deepEqual(rows.map((row) => [row.id, row.section]), [
    ["c", "open"],
    ["a", "open"],
    ["b", "recent"],
    ["d", "recent"],
    [OPEN_FOLDER, "folder"],
  ]);
  assert.equal(rows.find((row) => row.id === "a")?.description, "current window");
});

test("each row offers the default action its state calls for", () => {
  const rows = projectRows({
    registry,
    bindings: new Map([[w1, "c"], [w2, "a"]]),
    windows: [w1, w2],
    origin: w2,
    missing: new Set(["d"]),
  });
  const actions = (id: string) => rows.find((row) => row.id === id)?.actions;
  assert.deepEqual(actions("a"), ["new-window", "rename", "color", "forget"]);
  assert.deepEqual(actions("c"), ["focus", "new-window", "rename", "color", "forget"]);
  assert.deepEqual(actions("b"), ["open", "new-window", "rename", "color", "forget"]);
  assert.deepEqual(actions("d"), ["rename", "forget"]);
  assert.equal(rows.find((row) => row.id === "d")?.disabled, true);
  assert.equal(rows.find((row) => row.id === "a")?.disabled, undefined);
  assert.equal(rows.find((row) => row.id === "d")?.description, "missing");
  assert.equal(rows.find((row) => row.id === OPEN_FOLDER)?.actions, undefined);
});

test("badges carry the initials and the project's color", () => {
  const rows = projectRows({ registry, bindings: new Map(), windows: [], origin: w1, missing: new Set() });
  assert.deepEqual(rows[0]?.badge?.text, "BE");
  assert.match(rows[0]?.badge?.color ?? "", /^project\.color[0-9]$/);
});

test("the color list shows the project's badge in each of the ten colors, starting on the current one", () => {
  const rows = colorRows({ ...project("a", "Alpha", null), color: 4 });
  assert.equal(rows.length, 10);
  assert.deepEqual(rows.map((row) => row.badge?.color), Array.from({ length: 10 }, (_, index) => `project.color${index}`));
  assert.deepEqual(rows.filter((row) => row.selected).map((row) => row.id), ["4"]);
});
