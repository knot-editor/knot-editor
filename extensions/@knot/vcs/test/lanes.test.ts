import assert from "node:assert/strict";
import { test } from "node:test";
import { layOut, NO_LANES } from "../src/lanes.js";

type Commit = { id: string; parents: string[] };

/** Commits written as `child: parent parent`, newest first. */
const commits = (...lines: string[]): Commit[] =>
  lines.map((line) => {
    const [id = "", parents = ""] = line.split(":");
    return { id, parents: parents.split(" ").filter((parent) => parent !== "") };
  });

/** Each row as `id@lane above|below`, a line as `from>to`. */
const drawn = (rows: ReturnType<typeof layOut>["rows"]) =>
  rows.map(({ commit, graph }) => {
    const lines = (part: typeof graph.above) => (part ?? []).map(({ from, to }) => `${from}>${to}`).join(" ");
    return `${(commit as Commit).id}@${graph.dot.lane} ${lines(graph.above)}|${lines(graph.below)}`;
  });

const draw = (...lines: string[]) => drawn(layOut(NO_LANES, commits(...lines)).rows);

test("a line of commits stays in one lane from its tip to its root", () => {
  assert.deepEqual(draw("c: b", "b: a", "a:"), ["c@0 |0>0", "b@0 0>0|0>0", "a@0 0>0|"]);
});

test("a merge opens a lane that joins the other at the commit they share", () => {
  assert.deepEqual(draw("m: b t", "t: a", "b: a", "a:"), [
    "m@0 |0>0 0>1",
    "t@1 0>0 1>1|0>0 1>1",
    "b@0 0>0 1>1|1>1 0>0",
    "a@0 0>0 1>0|",
  ]);
});

test("a merge of a commit a lane already leads to goes to that lane", () => {
  assert.deepEqual(draw("x: t", "m: b t", "b:", "t:"), ["x@0 |0>0", "m@1 0>0|0>0 1>1 1>0", "b@1 0>0 1>1|0>0", "t@0 0>0|"]);
});

test("an octopus merge opens a lane for each parent", () => {
  assert.deepEqual(draw("o: a b c", "a:", "b:", "c:"), [
    "o@0 |0>0 0>1 0>2",
    "a@0 0>0 1>1 2>2|1>1 2>2",
    "b@1 1>1 2>2|2>2",
    "c@2 2>2|",
  ]);
});

test("a freed lane is taken by the next tip, and several roots each end their own", () => {
  assert.deepEqual(draw("b: a", "y: x", "a:", "z:", "x:"), [
    "b@0 |0>0",
    "y@1 0>0|0>0 1>1",
    "a@0 0>0 1>1|1>1",
    "z@0 1>1|1>1",
    "x@1 1>1|",
  ]);
});

test("a lane's color follows its index and repeats after the eighth", () => {
  const { rows } = layOut(NO_LANES, commits(...Array.from({ length: 9 }, (_, index) => `t${index}: r${index}`)));
  assert.deepEqual(rows.map((row) => row.graph.dot.color).slice(-2), ["graph.color7", "graph.color0"]);
  // A line that joins another lane keeps its own color.
  const merged = layOut(NO_LANES, commits("m: b t", "t: b", "b:")).rows;
  assert.deepEqual(merged[2]!.graph.above, [
    { from: 0, to: 0, color: "graph.color0" },
    { from: 1, to: 0, color: "graph.color1" },
  ]);
});

test("a parent listed before its child gets no line from it", () => {
  assert.deepEqual(draw("a:", "b: a", "c:"), ["a@0 |", "b@0 |", "c@0 |"]);
});

test("a repeated commit is left out", () => {
  assert.deepEqual(draw("b: a", "b: a", "a:"), ["b@0 |0>0", "a@0 0>0|"]);
});

test("lines wholly past the lanes a row draws are left out", () => {
  const { rows } = layOut(NO_LANES, commits(...Array.from({ length: 40 }, (_, index) => `t${index}: r${index}`)));
  assert.equal(rows.at(-1)!.graph.dot.lane, 39);
  assert.equal(rows.at(-1)!.graph.above!.length, 16);
});

test("the graph is the same whatever the page size", () => {
  const all = commits("m: c t", "x: t", "t: s a", "c: b", "b: a", "c: b", "s: r", "a: r", "r:", "z: r", "y:");
  const whole = layOut(NO_LANES, all).rows;
  for (let size = 1; size < all.length; size += 1) {
    let lanes = NO_LANES;
    const rows = [];
    for (let at = 0; at < all.length; at += size) {
      const page = layOut(lanes, all.slice(at, at + size));
      lanes = page.lanes;
      rows.push(...page.rows);
    }
    assert.deepEqual(rows, whole, `pages of ${size}`);
  }
});
