import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, settings } from "knot";
import * as host from "knot/testing";
import { INDENTATION_COMMAND, start } from "../src/extension.js";

const TEXT = "one\n\tsecond é\nthree\n";

// The windows open after `start`, so none has an editor to follow.
beforeEach(() => host.reset());

test("Change Indentation lists the actions and a tab size from 1 to 8", async () => {
  const document = host.addDocument({ text: TEXT });
  await start();
  host.openWindow({ documents: [document] });
  host.answer("showPicker", { kind: "selected", id: "size" });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run(INDENTATION_COMMAND);
  const [actions, sizes] = host.prompts().map((prompt) => prompt.options as {
    title: string; items: { id: string; label: string; description?: string }[];
  });
  assert.equal(actions!.title, "Select Action");
  assert.deepEqual(actions!.items.map((item) => item.label), [
    "Change Indent Size",
    "Change Tab Display Size",
    "Detect Indentation from Content",
    "Convert Indentation to Spaces",
    "Convert Indentation to Tabs",
    "Reindent Buffer",
    "Reindent Selected Lines",
  ]);
  assert.equal(sizes!.title, "Select Tab Size for Current File");
  assert.deepEqual(sizes!.items.map((item) => item.label), ["1", "2", "3", "4", "5", "6", "7", "8"]);
  assert.deepEqual(
    sizes!.items.filter((item) => item.description !== undefined).map((item) => item.label),
    ["4"],
  );
});

test("a size writes the document's own tab size, and dismissing writes nothing", async () => {
  const document = host.addDocument({ text: TEXT });
  const other = host.addDocument({ text: TEXT });
  await start();
  host.openWindow({ documents: [document] });
  host.openWindow({ documents: [other] });
  const pick = async (...answers: (string | null)[]) => {
    for (const id of answers) {
      host.answer("showPicker", id === null ? { kind: "dismissed" } : { kind: "selected", id });
    }
    await host.run(INDENTATION_COMMAND);
  };

  await pick("size", "7");
  assert.equal(await settings.get("editor.tabSize", { document }), 7);
  assert.equal(await settings.get("editor.tabSize", { document: other }), 4);
  assert.equal(await settings.get("editor.insertSpaces", { document }), true);

  await pick("indent-size", "3");
  assert.equal(await settings.get("editor.indentSize", { document }), 3);
  assert.equal(await settings.get("editor.tabSize", { document }), 7);
  assert.equal(await settings.get("editor.indentSize", { document: other }), "tabSize");

  await pick("size", null);
  await pick(null);
  assert.equal(await settings.get("editor.tabSize", { document }), 7);
});

test("the other actions run their native command and need an editor", async () => {
  const document = host.addDocument({ text: TEXT });
  await start();
  host.openWindow({ documents: [document] });
  const ran: string[] = [];
  const native = [
    ["detect", "editor.detect-indentation"],
    ["to-spaces", "editor.convert-indentation-to-spaces"],
    ["to-tabs", "editor.convert-indentation-to-tabs"],
    ["reindent", "editor.reindent-buffer"],
    ["reindent-selected", "editor.reindent-selected-lines"],
  ] as const;
  for (const [, name] of native) {
    await commands.register(name, () => {
      ran.push(name);
    });
  }
  for (const [id] of native) {
    host.answer("showPicker", { kind: "selected", id });
    await host.run(INDENTATION_COMMAND);
  }
  assert.deepEqual(ran, native.map(([, name]) => name));

  const empty = host.openWindow();
  assert.equal(await host.run(INDENTATION_COMMAND, { window: empty }), "unavailable");
});

test("the tab menu closes and splits, and the resource menu reveals and copies paths", async () => {
  await start();
  assert.deepEqual(
    host.menuItems("tab").map((item) => [item.command, item.group]),
    [
      ["workbench.close-tab", "1_close"],
      ["workbench.close-other-tabs", "1_close"],
      ["workbench.close-tabs-to-right", "1_close"],
      ["workbench.close-pane", "1_close"],
      ["workbench.split-horizontal", "2_split"],
      ["workbench.split-vertical", "2_split"],
    ],
  );
  assert.deepEqual(
    host.menuItems("resource").map((item) => [item.command, item.when ?? [], item.multiple ?? false]),
    [
      ["file.reveal", [], false],
      ["terminal.new-here", ["!resource:file"], false],
      ["file.copy-path", [], true],
      ["file.copy-relative-path", [], true],
      ["file.copy-name", [], true],
    ],
  );
});
