import assert from "node:assert/strict";
import { test } from "node:test";
import { refIn } from "../src/ref.js";

const REPO = "file:///repo";
const command = { name: "git.menu", arguments: { repository: REPO } };
const headers = (...lines: string[]) => `${lines.map((line) => `# branch.${line}`).join("\0")}\0? new.txt\0`;

test("a branch in step with its upstream shows its name", () => {
  const output = headers("oid 0123456789abcdef", "head main", "upstream origin/main", "ab +0 -0");
  assert.deepEqual(refIn(REPO, output), { label: "main", tooltip: "Branch main", command });
});

test("a diverged branch shows how far ahead and behind of its upstream it is", () => {
  const output = headers("oid 0123456789abcdef", "head main", "upstream origin/main", "ab +2 -1");
  assert.deepEqual(refIn(REPO, output), { label: "main ↑2 ↓1", tooltip: "Branch main, 2 ahead, 1 behind of origin/main", command });
  assert.equal(refIn(REPO, headers("oid 0123456789abcdef", "head main", "upstream origin/main", "ab +0 -3"))?.label, "main ↓3");
});

test("a detached HEAD shows the short commit ID", () => {
  const output = headers("oid 0123456789abcdef", "head (detached)");
  assert.deepEqual(refIn(REPO, output), { label: "0123456", tooltip: "Detached at 0123456", command });
});

test("a branch with no commit keeps its name", () => {
  assert.equal(refIn(REPO, headers("oid (initial)", "head main"))?.label, "main");
});

test("output without branch headers has no ref", () => {
  assert.equal(refIn(REPO, "? new.txt\0"), null);
});
