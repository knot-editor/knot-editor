import assert from "node:assert/strict";
import { test } from "node:test";
import { HISTORY_LIMIT, remembered } from "../src/history.js";

test("a new entry goes first, and a repeated one moves there", () => {
  assert.deepEqual(remembered([], "foo"), ["foo"]);
  assert.deepEqual(remembered(["foo"], "bar"), ["bar", "foo"]);
  assert.deepEqual(remembered(["baz", "bar", "foo"], "foo"), ["foo", "baz", "bar"]);
});

test("a full history drops its oldest entry", () => {
  const full = Array.from({ length: HISTORY_LIMIT }, (_, index) => `q${index}`);
  assert.deepEqual(remembered(full, "new"), ["new", ...full.slice(0, -1)]);
  assert.equal(remembered(full, "q5").length, HISTORY_LIMIT);
});
