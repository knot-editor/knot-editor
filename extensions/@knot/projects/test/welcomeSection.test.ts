import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { badgeOf, emptyRegistry } from "../src/registry.js";
import { OPEN_PROJECT, welcomeRows } from "../src/welcomeSection.js";

function project(id: string, name: string, root: string, lastOpenedAt: number | null) {
  return { id, name, roots: [root], color: null, createdAt: 1, lastOpenedAt };
}

const registry = {
  ...emptyRegistry(),
  projects: [
    project("a", "Alpha", "file:///src/alpha/", 1),
    project("b", "Beta", "file:///src/beta/", 3),
    project("c", "Gone", "file:///src/gone/", 5),
    project("d", "Delta", "file:///src/delta/", 2),
  ],
};

beforeEach(() => {
  host.reset();
  for (const root of ["alpha", "beta", "delta"]) host.seedFile(`file:///src/${root}/.keep`, "");
});

test("the rows are the other projects by recency, without missing ones", async () => {
  const rows = await welcomeRows(registry, ["file:///src/alpha/"], 5);
  assert.deepEqual(
    rows.map((row) => row.label),
    ["Beta", "Delta"],
  );
  assert.deepEqual(rows[0], {
    label: "Beta",
    detail: rows[0]!.detail,
    pills: [badgeOf(registry.projects.find((project) => project.id === "b")!)],
    command: OPEN_PROJECT,
    arguments: { id: "b" },
  });
});

test("the limit caps the rows", async () => {
  assert.deepEqual((await welcomeRows(registry, [], 1)).map((row) => row.label), ["Beta"]);
});
