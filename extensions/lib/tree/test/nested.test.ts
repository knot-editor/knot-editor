import assert from "node:assert/strict";
import { test } from "node:test";
import { withoutNested } from "../src/nested.js";

const outermost = (...paths: string[]) =>
  withoutNested(paths.map((path) => `file:///${path}`), (uri) => uri).map((uri) => uri.slice("file:///".length));

test("an item inside another one's folder is left out, whatever their order", () => {
  assert.deepEqual(outermost("a", "a/b/c.ts", "d.ts"), ["a", "d.ts"]);
  assert.deepEqual(outermost("a/b/c.ts", "d.ts", "a/b", "a"), ["d.ts", "a"]);
});

test("siblings and names that only start alike stay", () => {
  assert.deepEqual(outermost("a/x.ts", "a/y.ts", "ab", "a b"), ["a/x.ts", "a/y.ts", "ab", "a b"]);
});

test("the same URI twice stays once", () => {
  assert.deepEqual(outermost("a", "a", "a/b"), ["a"]);
});
