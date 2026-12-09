import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { commands, settings } from "knot";
import type { ExtensionBuffer } from "knot";
import * as host from "knot/testing";
import { start, VIEW_ID } from "../src/extension.js";

const noop = () => {};

beforeEach(async () => {
  host.reset();
  await commands.register("file.new", noop, { title: "New Document" });
  await commands.register("file.open", noop, { title: "Open…" });
  await commands.register("workspace.search-everywhere", noop, { title: "Search Everywhere" });
  host.bindKey("file.new", "cmd-n", false);
});

function surface(window: unknown) {
  const update = host.view(VIEW_ID).updates.find((candidate) => candidate.window === window);
  assert.ok(update, "the window has a surface");
  const editor = (update.layout as unknown as { children: { buffer: ExtensionBuffer }[] }).children[0]!;
  return editor.buffer;
}

test("a window's surface lists the commands that exist with their keys", async () => {
  const window = host.openWindow();
  await start();
  const buffer = surface(window);
  assert.equal(
    (await buffer.snapshot()).text,
    "# Start\n\n## Commands\n\nSearch Everywhere\nNew Document  cmd-n\nOpen…\n",
  );
  assert.deepEqual(host.lineActions(buffer).slice(4), ["workspace.search-everywhere", "file.new", "file.open"]);
});

test("a window opened later gets its own surface, and a closed window's ends", async () => {
  await start();
  const window = host.openWindow();
  await host.emit({ type: "windowOpened", window: { target: window } as never });
  const buffer = surface(window);
  host.closeWindow(window);
  await host.emit({ type: "windowClosed", window });
  await assert.rejects(buffer.snapshot());
});

test("changing the settings rebuilds every surface", async () => {
  const first = host.openWindow();
  const second = host.openWindow();
  await start();
  await settings.set("start.commands", ["file.open"]);
  for (const window of [first, second]) {
    assert.equal((await surface(window).snapshot()).text, "# Start\n\n## Commands\n\nOpen…\n");
  }
  await settings.set("start.commands", []);
  assert.equal((await surface(first).snapshot()).text, "# Start\n");
});
