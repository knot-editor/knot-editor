import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { documents, settings } from "knot";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { SCOPE } from "../src/settings.js";

beforeEach(() => host.reset());

const settle = async () => {
  for (let turn = 0; turn < 6; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

/** Asks with the cursor at the end of the document unless one is given. */
async function ask(document: string, prefix: string, cursor?: number) {
  const buffer = (await documents.get(document as never))!.buffer;
  cursor ??= (await buffer.snapshot()).range.endByteOffset;
  const client = await host.contractClient("knot:completion");
  await settle();
  return client.provideCompletions({
    document,
    revision: 0,
    cursorByteOffset: cursor,
    prefix,
    languageId: null,
    trigger: { kind: "invoked" },
  });
}

const labels = (result: { items: { label: string }[] }) => result.items.map((item) => item.label);

test("words of the current document come first, then those of other documents of the language", async () => {
  const a = host.addDocument({ uri: "file:///a.rs", text: "alpha alpine\nalpha\n", language: "rust" });
  host.addDocument({ uri: "file:///b.rs", text: "alphabet altitude\n", language: "rust" });
  host.addDocument({ uri: "file:///c.py", text: "alpacas\n", language: "python" });
  await start();
  const result = await ask(a, "al");
  assert.deepEqual(labels(result), ["alpha", "alpine", "alphabet", "altitude"]);
  assert.equal(result.incomplete, false);
  assert.deepEqual(result.items.map((item: { kind?: string; detail?: string }) => [item.kind, item.detail]), [
    ["word", undefined], ["word", undefined], ["word", "b.rs"], ["word", "b.rs"],
  ]);
});

test("short words are left out and the first character is matched ignoring case", async () => {
  const a = host.addDocument({ text: "ab Apple apricot bee\n" });
  await start();
  assert.deepEqual(labels(await ask(a, "a")), ["Apple", "apricot"]);
});

test("the word being typed is a candidate only when it occurs elsewhere", async () => {
  const a = host.addDocument({ text: "foobar fo\n" });
  const b = host.addDocument({ text: "foo foo\n", language: "rust" });
  await start();
  assert.deepEqual(labels(await ask(a, "fo", 9)), ["foobar"]);
  assert.deepEqual(labels(await ask(b, "fo", 3)), ["foo"]);
});

test("scope current ignores other documents and all reads every language", async () => {
  const a = host.addDocument({ text: "alpha\n", language: "rust" });
  host.addDocument({ text: "alpine\n", language: "python" });
  await start();
  assert.deepEqual(labels(await ask(a, "al")), ["alpha"]);
  await settings.set({ [SCOPE]: "all" });
  assert.deepEqual(labels(await ask(a, "al")), ["alpha", "alpine"]);
  await settings.set({ [SCOPE]: "current" });
  assert.deepEqual(labels(await ask(a, "al")), ["alpha"]);
});

test("edits update the index line by line, including inserted and removed lines", async () => {
  const a = host.addDocument({ text: "one\ntwo words\nthree\n" });
  await start();
  const buffer = (await documents.get(a))!.buffer;
  const edit = async (startByteOffset: number, endByteOffset: number, text: string) => {
    const { revision } = await buffer.snapshot();
    await buffer.applyEdits([{ range: { startByteOffset, endByteOffset }, text }], { ifRevision: revision });
    await settle();
  };
  assert.deepEqual(labels(await ask(a, "t")).sort(), ["three", "two"]);
  await edit(4, 7, "tiny\ntall"); // "two" becomes two lines
  assert.deepEqual(labels(await ask(a, "t")).sort(), ["tall", "three", "tiny"]);
  await edit(4, 9, ""); // removes "tiny\n"
  assert.deepEqual(labels(await ask(a, "t")).sort(), ["tall", "three"]);
  await edit(0, 3, "");
  assert.deepEqual(labels(await ask(a, "o")).sort(), []);
  await edit(0, 0, "tö "); // not long enough
  assert.deepEqual(labels(await ask(a, "t")).sort(), ["tall", "three"]);
  await edit(0, 0, "tötal ");
  assert.deepEqual(labels(await ask(a, "t")).sort(), ["tall", "three", "tötal"]);
});

test("typing offers words only in a language, after words.minLength characters", async () => {
  const a = host.addDocument({ text: "alpha\n" });
  await start();
  const client = await host.contractClient("knot:completion");
  await settle();
  const typed = async (prefix: string, languageId: string | null) =>
    labels(await client.provideCompletions({
      document: a, revision: 0, cursorByteOffset: 6, prefix, languageId, trigger: { kind: "typed" },
    }));
  assert.deepEqual(await typed("al", "rust"), []);
  assert.deepEqual(await typed("alp", "rust"), ["alpha"]);
  assert.deepEqual(await typed("alp", null), []);
  assert.deepEqual(await typed("alp", "markdown"), []);
});

test("words.enabled turns it off and it answers nothing", async () => {
  const a = host.addDocument({ text: "alpha\n" });
  await start();
  assert.deepEqual(labels(await ask(a, "al")), ["alpha"]);
  await settings.set({ "words.enabled": false });
  assert.deepEqual(labels(await ask(a, "al")), []);
});
