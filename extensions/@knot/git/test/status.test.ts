import assert from "node:assert/strict";
import { test } from "node:test";
import { headPathIn } from "../src/status.js";

const rename = "2 R. N... 100644 100644 100644 aaa bbb R100 new name.txt\0old name.txt\0";

test("a staged rename's HEAD path is its origin", () => {
  assert.equal(headPathIn(`1 M. N... 100644 100644 100644 a b other.txt\0${rename}`, "new name.txt"), "old name.txt");
});

test("other paths are their own HEAD path", () => {
  assert.equal(headPathIn(rename, "other.txt"), "other.txt");
  assert.equal(headPathIn(rename, "old name.txt"), "old name.txt");
});
