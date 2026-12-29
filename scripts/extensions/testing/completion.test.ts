import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { completion } from "knot";
import * as host from "knot/testing";

beforeEach(() => host.reset());

test("a blank query matches every candidate in order", async () => {
  assert.deepEqual(await completion.match("  ", ["b", "a"]), [{ index: 0, ranges: [] }, { index: 1, ranges: [] }]);
});
