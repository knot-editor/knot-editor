import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { register } from "./backend.js";

beforeEach(() => host.reset());

test("a backend is listed from its registration until that is disposed", async () => {
  await start();
  const client = await vcs.client();
  assert.deepEqual(await client.backends(), []);
  const one = await register("one");
  await register("two");
  assert.deepEqual(await client.backends(), ["one", "two"]);
  await one[Symbol.asyncDispose]();
  assert.deepEqual(await client.backends(), ["two"]);
});

test("of two registrations of an ID the later one holds it", async () => {
  await start();
  const client = await vcs.client();
  const first = await register("one");
  const second = await register("one");
  await first[Symbol.asyncDispose]();
  assert.deepEqual(await client.backends(), ["one"]);
  await second[Symbol.asyncDispose]();
  assert.deepEqual(await client.backends(), []);
});
