import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { buffers } from "knot";
import * as host from "knot/testing";

beforeEach(() => host.reset());

test("a buffer holds the text it was last given", async () => {
  const buffer = await buffers.create({ text: "a" });
  const before = await buffer.snapshot();
  await buffer.setText("b");
  const after = await buffer.snapshot();
  assert.deepEqual([before.text, after.text], ["a", "b"]);
  assert.notEqual(before.revision, after.revision);
});
