import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { completionContract, pasteContract } from "knot";
import { defineContract, s } from "knot/contract";
import type { ContractCallContext } from "knot/contract";
import * as host from "knot/testing";

beforeEach(() => host.reset());

const greeter = defineContract("greeter", { greet: s.fn(s.string(), s.string()) });

test("a client binds to the latest registration and falls back when it is disposed", async () => {
  await assert.rejects(greeter.client(), { code: "ContractNotFound" });
  await greeter.serve({ greet: (name) => `hello ${name}` });
  const later = await greeter.serve({ greet: (name) => `hi ${name}` });
  assert.equal(await (await greeter.client()).greet("knot"), "hi knot");
  await later[Symbol.asyncDispose]();
  assert.equal(await (await greeter.client()).greet("knot"), "hello knot");
});

test("a held client rejects once disposed, and provider failures cross back", async () => {
  const registration = await greeter.serve({
    greet: () => { throw new Error("provider broke"); },
  });
  const client = await greeter.client();
  await assert.rejects(client.greet("knot"), { code: "ProviderFailure", message: "provider broke" });
  await registration[Symbol.asyncDispose]();
  await assert.rejects(client.greet("knot"), { code: "ContractNotFound" });
});

test("a provider sees the caller's window", async () => {
  const window = host.openWindow({ roots: [] });
  const same = defineContract("same", { same: s.fn(s.void(), s.boolean()) });
  await same.serve({ same: (_, context) => context.window === window });
  assert.equal(await (await same.client()).same(), true);
});

test("a provider receives a cancellation signal", async () => {
  const live = defineContract("live", { live: s.fn(s.void(), s.boolean()) });
  await live.serve({ live: (_, context) => !context.signal.aborted });
  assert.equal(await (await live.client()).live(), true);
});

test("callbacks and disposables cross a contract", async () => {
  const jobs = defineContract("jobs", {
    define: s.fn(s.object({ id: s.string(), command: s.callback(s.string(), s.string()) }), s.disposable()),
  });
  const defined: string[] = [];
  let removed = 0;
  await jobs.serve({
    define: async ({ id, command }) => {
      defined.push(`${id}: ${await command("make")}`);
      return { [Symbol.asyncDispose]: async () => { removed += 1; } };
    },
  });
  const handle = await (await jobs.client()).define({ id: "build", command: (line) => `run ${line}` });
  assert.deepEqual(defined, ["build: run make"]);
  await handle[Symbol.asyncDispose]();
  await handle[Symbol.asyncDispose]();
  assert.equal(removed, 1);
});

test("a callback receives the context a method does", async () => {
  const window = host.openWindow({ roots: [] });
  const asks = defineContract("asks", { ask: s.fn(s.callback(s.void(), s.boolean()), s.boolean()) });
  await asks.serve({ ask: (callback) => callback() });
  const answer = await (await asks.client()).ask(
    (_, context: ContractCallContext) => context.window === window && !context.signal.aborted,
  );
  assert.equal(answer, true);
});

test("serve requires every method", async () => {
  await assert.rejects(greeter.serve({} as never), TypeError);
});

test("Knot's contracts are served under knot: names the test calls with contractClient", async () => {
  await completionContract.serve({
    provideCompletions: (request) => ({ items: [{ label: request.prefix, insertText: request.prefix }] }),
  });
  const served = await pasteContract("markdown").serve({ providePaste: () => "answer" });
  const completion = await host.contractClient("knot:completion");
  assert.deepEqual(await completion.provideCompletions({ prefix: "a" }), { items: [{ label: "a", insertText: "a" }] });
  const paste = await host.contractClient("knot:paste.markdown");
  assert.equal(await paste.providePaste({}), "answer");
  await served[Symbol.asyncDispose]();
  await assert.rejects(host.contractClient("knot:paste.markdown"), { code: "ContractNotFound" });
  assert.throws(() => pasteContract(""), TypeError);
  await assert.rejects(completionContract.serve({} as never), TypeError);
});
