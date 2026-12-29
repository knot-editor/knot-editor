import assert from "node:assert/strict";
import { test } from "node:test";
import type { ExtensionBuffer } from "knot";
import { choiceOf, commitArea, folderOf, type PanelState } from "../src/commitLayout.js";

const WORK = { backend: "one", root: "file:///work" };
const OTHER = { backend: "one", root: "file:///home/me/other" };
const HOME = "file:///home/me/";

const state = (changes: Partial<PanelState> = {}): PanelState => ({
  repository: WORK,
  label: null,
  choices: [],
  history: false,
  buffer: {} as ExtensionBuffer,
  empty: true,
  available: [
    { id: "amend", label: "Amend" },
    { id: "signoff", label: "Sign-off", tooltip: "Add a Signed-off-by line" },
  ],
  options: [],
  committing: false,
  modifier: "⌘",
  ...changes,
});

const members = (changes?: Partial<PanelState>) => commitArea(state(changes)).children as any[];
const header = (changes?: Partial<PanelState>) => members(changes)[0].items as any[];
const headerText = (changes?: Partial<PanelState>) => header(changes)[0].text.map((piece: { text: string }) => piece.text).join("");
const controls = (changes?: Partial<PanelState>) => members(changes)[2].items as any[];
const button = (changes?: Partial<PanelState>) => {
  const { label, disabled } = controls(changes).at(-1);
  return [label, disabled];
};

test("the panel is a header, a framed message editor that keeps its height, and the options before Commit", () => {
  const [, editor] = members();
  assert.deepEqual(members().map((member) => member.type), ["controls", "editor", "controls"]);
  assert.equal(commitArea(state()).dividers, false);
  assert.deepEqual([editor.frame, editor.resize, editor.placeholder], [true, "commit-message", "Commit message (⌘⏎ to commit)"]);
  assert.deepEqual(controls({ options: ["signoff"] }).map((item) => [item.type, item.label, item.checked, item.tooltip]), [
    ["checkbox", "Amend", false, undefined],
    ["checkbox", "Sign-off", true, "Add a Signed-off-by line"],
    ["button", "Commit", undefined, undefined],
  ]);
});

test("Commit needs a message, except when amending, and no commit running", () => {
  assert.deepEqual(button(), ["Commit", true]);
  assert.deepEqual(button({ empty: false }), ["Commit", false]);
  assert.deepEqual(button({ options: ["signoff"] }), ["Commit", true]);
  assert.deepEqual(button({ options: ["amend"] }), ["Commit", false]);
  assert.deepEqual(button({ empty: false, committing: true }), ["Committing…", true]);
});

test("the header names the repository in bold and its ref, with the history button and no switch for a lone repository", () => {
  assert.equal(headerText(), "Commit to work");
  assert.equal(headerText({ label: "main ↑1" }), "Commit to work on main ↑1");
  const [label, ...others] = header({ choices: [choiceOf(WORK, null, WORK, null)] });
  assert.deepEqual([label.text[1].fontWeight, label.text[1].command], [700, undefined]);
  assert.deepEqual(
    others.map((item) => [item.type, item.icon, item.command, item.disabled]),
    [["button", "vcs.commit.history", "vcs.commitMessageHistory", true]],
  );
  assert.equal(header({ history: true })[1].disabled, false);
});

test("with several repositories the name and a dropdown offer them, each with its ref and folder", () => {
  const choices = [choiceOf(WORK, "main", WORK, HOME), choiceOf(OTHER, null, WORK, HOME)];
  const [label, , dropdown] = header({ choices });
  assert.deepEqual(choices, [
    { id: "one\0file:///work", label: "work", description: "main", detail: "/work", selected: true },
    { id: "one\0file:///home/me/other", label: "other", detail: "~/other" },
  ]);
  assert.deepEqual([label.text[1].command, label.text[1].options], ["vcs.commit.chooseRepository", choices]);
  assert.deepEqual(
    [dropdown.type, dropdown.icon, dropdown.command, dropdown.options],
    ["dropdown", "vcs.commit.repository", "vcs.commit.chooseRepository", choices],
  );
});

test("a folder is shown from the home folder", () => {
  assert.equal(folderOf("file:///home/me", HOME), "~");
  assert.equal(folderOf("file:///home/me/a%20b/", HOME), "~/a b");
  assert.equal(folderOf("file:///home/merry", HOME), "/home/merry");
  assert.equal(folderOf("file:///home/me", null), "/home/me");
});
