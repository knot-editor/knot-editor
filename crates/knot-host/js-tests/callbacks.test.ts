import assert from "node:assert/strict";
import { test } from "node:test";
import { loadBootstrap, stubBindings } from "./harness.js";

let nextRegistration = 10;
let callResult = "null";
const stub = stubBindings({
  respond: ({ operation }) =>
    operation === "serveContract" ? nextRegistration++
      : operation === "contractClient" ? 9
      : operation === "callContract" || operation === "callCallback" ? callResult
      : null,
});
const host = await loadBootstrap(stub);
const { defineContract, s } = host.contractModule("@example/tasks");
const tasks = defineContract("tasks", {
  define: s.fn(
    s.object({ id: s.string(), command: s.callback(s.string(), s.string()), later: s.optional(s.callback(s.void(), s.void())) }),
    s.disposable(),
  ),
  watch: s.fn(s.void(), s.nullable(s.callback(s.int(), s.void()))),
});

type Provider = (registration: number, method: string, argument: string, window: null) =>
  Promise<{ result?: string; error?: string }>;
const callProvider = (globalThis as unknown as { __knotCallProvider: Provider }).__knotCallProvider;

test("a client sends a function as a registered handle that its owner runs", async () => {
  stub.calls.length = 0;
  nextRegistration = 10;
  callResult = '{"$callback":3}';
  const client = await tasks.client();
  const command = (line: string) => `run ${line}`;
  const handle = await client.define({ id: "build", command });
  const callback = stub.calls.find((call) => call.operation === "serveContract")!;
  const { owner, name, schema } = callback.args[0] as { owner: string; name: string; schema: string };
  assert.deepEqual([owner, name], ["knot", "callback"]);
  assert.deepEqual(JSON.parse(schema), {
    call: { kind: "fn", argument: { kind: "string" }, result: { kind: "string" } },
  });
  assert.deepEqual(stub.calls.find((call) => call.operation === "callContract")?.args, [
    { client: 9, method: "define", argument: '{"id":"build","command":{"$callback":10}}', window: null },
  ]);
  assert.deepEqual(await callProvider(10, "call", '"make"', null), { result: '"run make"' });

  await client.define({ id: "again", command });
  assert.equal(stub.calls.filter((call) => call.operation === "serveContract").length, 1, "one function registers once");

  stub.calls.length = 0;
  callResult = "null";
  await handle[Symbol.asyncDispose]();
  assert.deepEqual(stub.calls, [{ operation: "callCallback", args: [{ handle: 3, argument: "null", window: null }] }]);
});

test("a served method receives functions that call back through the host", async () => {
  stub.calls.length = 0;
  nextRegistration = 20;
  let received: (line: number) => Promise<void> = async () => {};
  const watcher = host.contractModule("@example/tasks").defineContract("watchers", {
    watch: s.fn(s.callback(s.int(), s.void()), s.void()),
  });
  await watcher.serve({ watch: (callback: typeof received) => { received = callback; } } as never);
  const registration = nextRegistration - 1;
  assert.deepEqual(await callProvider(registration, "watch", '{"$callback":7}', null), { result: "null" });
  stub.calls.length = 0;
  callResult = "null";
  assert.equal(await received(4), undefined);
  assert.deepEqual(stub.calls, [{ operation: "callCallback", args: [{ handle: 7, argument: "4", window: null }] }]);
});

test("a served method returns a function or a disposable as a handle", async () => {
  stub.calls.length = 0;
  nextRegistration = 30;
  let disposed = 0;
  await tasks.serve({
    define: () => ({ [Symbol.asyncDispose]: async () => { disposed += 1; } }),
    watch: () => null,
  } as never);
  const answer = await callProvider(30, "define", '{"id":"x","command":{"$callback":7}}', null);
  assert.equal(answer.result, '{"$callback":31}');
  assert.equal(disposed, 0);
  stub.calls.length = 0;
  assert.deepEqual(await callProvider(31, "call", "null", null), { result: "null" });
  assert.equal(disposed, 1);
  assert.deepEqual(stub.calls, [{ operation: "unregisterProvider", args: [{ registration: 31 }] }]);
  assert.equal((await callProvider(30, "watch", "null", null)).result, "null", "an absent optional callback stays null");
});

test("a non-function sent as a callback is a TypeError", async () => {
  const client = await tasks.client();
  await assert.rejects(client.define({ id: "x", command: "make" as never }), /a callback requires a function/);
});
