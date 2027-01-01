import assert from "node:assert/strict";
import { test } from "node:test";
import { errorCode, isGone } from "../src/js/bootstrap/errors.js";
import { utf8Length } from "../src/js/bootstrap/text.js";

const coded = (code: unknown) => Object.assign(new Error("failed"), { code });

test("errorCode reads only a string code", () => {
  assert.equal(errorCode(coded("BufferClosed")), "BufferClosed");
  for (const error of [coded(7), new Error("failed"), "BufferClosed", null, undefined]) {
    assert.equal(errorCode(error), undefined);
  }
});

test("isGone accepts the codes of a target that went away", () => {
  for (const code of ["InvalidTarget", "ViewNotFound", "BufferClosed", "OwnershipDisposed", "Cancelled"]) {
    assert.ok(isGone(coded(code)), code);
  }
  for (const error of [coded("RevisionConflict"), coded("ContractNotFound"), new Error("Cancelled"), null, undefined]) {
    assert.ok(!isGone(error), String(error));
  }
});

test("utf8Length counts the bytes the host stores", () => {
  const cases = { "": 0, abc: 3, "é": 2, "€": 3, "😀": 4, "a😀é": 7, "\ud83d": 3, "\ude00x": 4, "\ud83dx": 4 };
  for (const [text, length] of Object.entries(cases)) {
    assert.equal(utf8Length(text), length, JSON.stringify(text));
    assert.equal(length, Buffer.byteLength(text), JSON.stringify(text));
  }
});
