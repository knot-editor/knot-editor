import assert from "node:assert/strict";
import { test } from "node:test";
import * as host from "knot/testing";
import { start } from "../src/extension.js";

test("the command, the result, and the toggle keys are bound", async () => {
  host.reset();
  await start();
  const bindings = host.bindings();
  const keys = bindings.map((binding) => binding.key ?? "");
  assert.ok(keys.some((key) => key.endsWith("-shift-f")));
  assert.ok(keys.includes("f4") && keys.includes("shift-f4"));
  // The toggles of the popup and of a results tab's bar.
  const toggles = bindings.filter((binding) => /-alt-[cwr]$/.test(binding.key ?? ""));
  assert.deepEqual(toggles.map((binding) => binding.view), ["picker", "bar", "picker", "bar", "picker", "bar"]);
});
