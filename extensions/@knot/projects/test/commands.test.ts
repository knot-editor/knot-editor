import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { recovery, settings } from "knot";
import type { WindowTarget } from "knot";
import * as host from "knot/testing";
import { ALPHA, BETA, registry, seedProject, seedSession, session, startLaunched } from "./support.js";

beforeEach(() => host.reset());

test("names need not be unique, and renaming to blank restores the inferred name", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("b", "Beta", [BETA]);
  host.openWindow();
  await startLaunched();
  const rename = async (value: string) => {
    host.answer("showPicker", { kind: "action", id: "a", action: "rename", query: "" });
    host.answer("showInput", { kind: "accepted", value, highlighted: null });
    host.answer("showPicker", { kind: "dismissed" });
    await host.run("projects.open");
  };
  await rename("beta");
  assert.deepEqual(registry().projects.map((project) => project.name), ["beta", "Beta"]);
  await rename("alpha");
  assert.equal((host.prompts().filter((prompt) => prompt.kind === "showInput").at(-1)?.options as { value: string }).value, "beta");
  assert.equal(registry().projects[0]?.name, null);
});

test("the current project's palette commands act on this window's project", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedSession("a", "active");
  const window = host.openWindow({ roots: [ALPHA] });
  const loose = host.openWindow();
  await startLaunched();
  await host.run("projects.rename-current", { window: loose });
  assert.deepEqual(host.messages(), ["this window is not part of a project"]);
  host.answer("showInput", { kind: "accepted", value: "Renamed", highlighted: null });
  await host.run("projects.rename-current", { window });
  assert.equal(registry().projects[0]?.name, "Renamed");
  host.answer("showPicker", { kind: "selected", id: "3" });
  await host.run("projects.color-current", { window });
  assert.equal((registry().projects[0] as { color?: number }).color, 3);
});

test("forgetting warns about suspended text and releases it only after both deletes", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  const draft = host.addDocument({ text: "unsaved" });
  host.openWindow({ documents: [draft] });
  const capture = (await recovery.retain(draft)).id;
  seedSession("a", "suspended", [{ entries: [{ document: draft, capture }] }]);
  await startLaunched();

  const forget = async () => {
    host.answer("showPicker", { kind: "action", id: "a", action: "forget", query: "" });
    host.answer("showPicker", { kind: "dismissed" });
    await host.run("projects.open");
  };
  host.answer("showConfirmation", { kind: "confirmed" });
  host.failNext("storage.delete", "StorageUnavailable");
  await forget();
  const confirmation = host.prompts().find((prompt) => prompt.kind === "showConfirmation");
  assert.match(
    (confirmation?.options as { message: string }).message,
    /1 unsaved document in its suspended session will be discarded/,
  );
  assert.deepEqual(host.captureIds(), [capture]);
  assert.match(host.messages()[0]!, /cannot forget project: StorageUnavailable/);

  host.answer("showConfirmation", { kind: "confirmed" });
  seedProject("a", "Alpha", [ALPHA]);
  await forget();
  assert.deepEqual(registry().projects, []);
  assert.equal(session("a"), undefined);
  assert.deepEqual(host.captureIds(), []);
});

test("forgetting the active project leaves its window as it is", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedSession("a", "active");
  const window = host.openWindow({ roots: [ALPHA] });
  await startLaunched();
  host.answer("showConfirmation", { kind: "confirmed" });
  host.answer("showPicker", { kind: "action", id: "a", action: "forget", query: "" });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("projects.open", { window });
  const confirmation = host.prompts().find((prompt) => prompt.kind === "showConfirmation");
  assert.equal((confirmation?.options as { message: string }).message, "Open documents and folders stay open.");
  assert.deepEqual(registry().projects, []);
  assert.deepEqual(host.rootsOf(window), [ALPHA]);
});

test("a dismissed confirmation forgets nothing", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  host.openWindow();
  await startLaunched();
  host.answer("showConfirmation", { kind: "dismissed" });
  host.answer("showPicker", { kind: "action", id: "a", action: "forget", query: "" });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("projects.open");
  assert.equal(registry().projects.length, 1);
});

test("opens in a new window by default, and the alternate accept replaces", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("b", "Beta", [BETA]);
  const origin = host.openWindow();
  await startLaunched();
  assert.equal(await settings.get("projects.openInNewWindow"), true);

  // Enter follows the setting: a new window, leaving the origin as it is.
  host.answer("showPicker", { kind: "selected", id: "a" });
  await host.run("projects.open", { window: origin });
  assert.equal(host.replaced().length, 1);
  assert.deepEqual(host.rootsOf(origin), []);
  assert.equal(host.windowTargets().length, 2);

  // The alternate accept does the opposite: it replaces the origin window.
  host.answer("showPicker", { kind: "selected", id: "b", alternate: true });
  await host.run("projects.open", { window: origin });
  assert.equal(host.replaced().length, 2);
  assert.equal(host.windowTargets().length, 2);
  assert.deepEqual(
    host.windowTargets().map(host.rootsOf).filter((roots) => roots.length > 0).sort(),
    [[ALPHA], [BETA]],
  );
});

test("with the setting off, Enter replaces and the alternate accept opens new", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("b", "Beta", [BETA]);
  const origin = host.openWindow();
  await settings.set("projects.openInNewWindow", false);
  await startLaunched();

  host.answer("showPicker", { kind: "selected", id: "a" });
  await host.run("projects.open", { window: origin });
  assert.equal(host.replaced().length, 1);
  assert.deepEqual(host.windowTargets().map(host.rootsOf), [[ALPHA]]);

  const [current] = host.windowTargets();
  host.answer("showPicker", { kind: "selected", id: "b", alternate: true });
  await host.run("projects.open", { window: current! });
  assert.equal(host.replaced().length, 2);
  assert.deepEqual(host.rootsOf(current!), [ALPHA]);
  assert.equal(host.windowTargets().length, 2);
});

test("selecting from the picker opens a recent project in this window and focuses an open one", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("b", "Beta", [BETA]);
  const origin = host.openWindow();
  await settings.set("projects.openInNewWindow", false);
  await startLaunched();

  host.answer("showPicker", { kind: "dismissed" });
  await host.run("projects.open");
  assert.equal(host.replaced().length, 0);

  // Open in New Window leaves this window as it is.
  host.answer("showPicker", { kind: "action", id: "b", action: "new-window", query: "" });
  await host.run("projects.open", { window: origin });
  assert.equal(host.replaced().length, 1);
  assert.deepEqual(host.rootsOf(origin), []);
  assert.deepEqual(host.windowTargets().map(host.rootsOf).filter((roots) => roots.length > 0), [[BETA]]);

  // A project that is already open is focused, not opened again.
  host.answer("showPicker", { kind: "selected", id: "b" });
  await host.run("projects.open", { window: origin });
  assert.equal(host.replaced().length, 1);
  assert.equal(host.windowTargets().length, 2);

  // The alternate accept opens a recent project in a window of its own.
  host.answer("showPicker", { kind: "selected", id: "a", alternate: true });
  await host.run("projects.open", { window: origin });
  assert.equal(host.replaced().length, 2);
  assert.deepEqual(host.rootsOf(origin), []);
  assert.equal(host.windowTargets().length, 3);
});

test("a new project window opens with the project's roots", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedSession("a", "active");
  const window = host.openWindow({ roots: [ALPHA] });
  const loose = host.openWindow();
  await startLaunched();
  await host.run("projects.new-window", { window: loose });
  assert.deepEqual(host.messages(), ["this window is not part of a project"]);
  await host.run("projects.new-window", { window });
  assert.deepEqual(host.windowTargets().map(host.rootsOf), [[ALPHA], [], [ALPHA]]);
});

test("a project whose roots are gone is disabled and offers only rename and forget", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  seedProject("m", "Gone", ["file:///gone/"]);
  host.removeFile("file:///gone/.keep");
  host.openWindow();
  await startLaunched();
  host.answer("showPicker", { kind: "action", id: "m", action: "forget", query: "" });
  host.answer("showConfirmation", { kind: "confirmed" });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("projects.open");
  const [first, , second] = host.prompts();
  const rows = (first?.options as { items: { id: string; description?: string; disabled?: boolean; actions?: string[] }[] }).items;
  const gone = rows.find((row) => row.id === "m");
  assert.deepEqual([gone?.description, gone?.disabled, gone?.actions], ["missing", true, ["rename", "forget"]]);
  assert.equal(host.replaced().length, 0);
  assert.deepEqual(registry().projects.map((project) => project.id), ["a"]);
  // The picker reopens without the forgotten project.
  const reopened = (second?.options as { items: { id: string }[] }).items;
  assert.deepEqual(reopened.map((row) => row.id), ["a", "open-folder"]);
});

test("an action that asks for more reopens the picker with the earlier query", async () => {
  seedProject("a", "Alpha", [ALPHA]);
  host.openWindow();
  await startLaunched();
  host.answer("showPicker", { kind: "action", id: "a", action: "rename", query: "alp" });
  host.answer("showInput", { kind: "dismissed" });
  host.answer("showPicker", { kind: "dismissed" });
  await host.run("projects.open");
  const pickers = host.prompts().filter((prompt) => prompt.kind === "showPicker");
  assert.deepEqual(pickers.map((prompt) => (prompt.options as { query: string }).query), ["", "alp"]);
});

test("Open Folder asks for a folder in this window", async () => {
  host.openWindow();
  await startLaunched();
  host.answer("showPicker", { kind: "selected", id: "open-folder" });
  host.answer("pickFolder", { kind: "dismissed" });
  await host.run("projects.open");
  assert.equal(host.prompts().filter((prompt) => prompt.kind === "pickFolder").length, 1);
});

const FOLDER = "file:///src/folder/";

async function openFolderFromPicker(origin: WindowTarget) {
  host.answer("showPicker", { kind: "selected", id: "open-folder" });
  host.answer("pickFolder", { kind: "selected", uri: FOLDER });
  await host.run("projects.open", { window: origin });
}

test("Open Folder opens a new window from a rooted origin when set", async () => {
  const origin = host.openWindow({ roots: [ALPHA] });
  await startLaunched();
  assert.equal(await settings.get("projects.openInNewWindow"), true);
  await openFolderFromPicker(origin);
  assert.deepEqual(host.rootsOf(origin), [ALPHA]);
  assert.deepEqual(host.windowTargets().map(host.rootsOf).sort(), [[ALPHA], [FOLDER]]);
});

test("Open Folder reuses a rootless origin even when set", async () => {
  const origin = host.openWindow();
  await startLaunched();
  await openFolderFromPicker(origin);
  assert.deepEqual(host.windowTargets(), [origin]);
  assert.deepEqual(host.rootsOf(origin), [FOLDER]);
});

test("Open Folder leaves a rootless origin with documents alone when set", async () => {
  const draft = host.addDocument({ text: "unsaved" });
  const origin = host.openWindow({ documents: [draft] });
  await startLaunched();
  await openFolderFromPicker(origin);
  assert.deepEqual(host.rootsOf(origin), []);
  assert.deepEqual(host.windowTargets().map(host.rootsOf).sort(), [[], [FOLDER]]);
});

test("Open Folder replaces in place with the setting off", async () => {
  const origin = host.openWindow({ roots: [ALPHA] });
  await settings.set("projects.openInNewWindow", false);
  await startLaunched();
  await openFolderFromPicker(origin);
  assert.deepEqual(host.windowTargets(), [origin]);
  assert.deepEqual(host.rootsOf(origin), [FOLDER]);
});
