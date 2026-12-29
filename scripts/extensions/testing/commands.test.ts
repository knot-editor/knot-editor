import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, completion, diff, documents, files, workbench } from "knot";
import type { CommandContext } from "knot";
import * as host from "knot/testing";

beforeEach(() => host.reset());

/** The context of a command run in the first window. */
async function capture(): Promise<CommandContext> {
  let captured: CommandContext | undefined;
  const registration = await commands.register("test.capture", (context) => {
    captured = context;
  });
  await host.run("test.capture");
  await registration[Symbol.asyncDispose]();
  return captured!;
}

test("a command gets the selected document's buffer, or none in a window without one", async () => {
  const window = host.openWindow();
  const { buffer, editor } = await capture();
  assert.deepEqual([buffer, editor], [null, null]);
  host.present(window, host.addDocument({ text: "x" }));
  assert.equal((await (await capture()).buffer!.snapshot()).text, "x");
});

test("what native code computes is not faked", async () => {
  const document = host.addDocument({ text: "one" });
  host.openWindow({ documents: [document] });
  const { buffer, editor } = await capture();
  const calls: [string, () => unknown][] = [
    ["buffer.find", () => buffer!.find("one")],
    ["buffer.applyEdits", () => buffer!.applyEdits([], { ifRevision: 0 })],
    ["editor.selection", () => editor!.selection()],
    ["workbench.editor", () => workbench.editor(null as never)],
    ["workbench.replaceWindows", () => workbench.replaceWindows({ suspend: [], windows: [] })],
    ["documents.symbols", () => documents.symbols(document)],
    ["files.searchText", () => files.searchText("file:///p", "one")],
    ["diff", () => diff("a", "b")],
    ["matching a query", () => completion.match("o", ["one"])],
  ];
  for (const [name, call] of calls) {
    await assert.rejects(async () => call(), { message: `not faked: ${name}` });
  }
});

test("a handler reports unavailable through commands.unavailable", async () => {
  host.openWindow();
  await commands.register("test.unavailable", () => commands.unavailable());
  assert.equal(await host.run("test.unavailable"), "unavailable");
  assert.deepEqual(await commands.invoke("test.unavailable"), { kind: "unavailable" });
});
