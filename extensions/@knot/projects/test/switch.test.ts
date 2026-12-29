import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import type { DocumentId } from "knot";
import * as host from "knot/testing";
import { problem } from "../src/switch.js";
import { ALPHA, seedProject, seedSession, startLaunched } from "./support.js";

beforeEach(() => host.reset());

test("a project already open in a window is focused instead of switched", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedSession("a", "active");
  const window = host.openWindow({ roots: [ALPHA] });
  const other = host.openWindow();
  await startLaunched();
  host.answer("showPicker", { kind: "selected", id: "a" });
  await host.run("projects.open", { window: other });
  assert.deepEqual(host.messages(), []);
  assert.equal(host.focusedWindow(), window);
});

test("an unreadable or rootless project is reported and never switched to", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("e", "Empty", []);
  host.setRecord("session:a", { schema: 9 });
  host.openWindow();
  await startLaunched();
  for (const id of ["a", "e"]) {
    host.answer("showPicker", { kind: "selected", id });
    await host.run("projects.open");
  }
  assert.deepEqual(host.messages(), [
    "Alpha has a session record this version cannot read; it is kept unchanged",
    "Empty has no root",
  ]);
  assert.deepEqual(host.record("session:a"), { schema: 9 });
});

test("restore problems name the entry", () => {
  assert.equal(problem({ kind: "missing" }, { uri: "file:///a/notes.md" }), "notes.md no longer exists");
  assert.equal(
    problem({ kind: "failed", code: "InvalidUtf8", message: "" }, {}),
    "an untitled document could not be restored (InvalidUtf8)",
  );
  assert.equal(problem({ kind: "opened", document: "d" as DocumentId }, {}), null);
});
