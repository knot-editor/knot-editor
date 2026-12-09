import assert from "node:assert/strict";
import { test } from "node:test";
import { orderSections, render } from "../src/sections.js";
import type { Section } from "../src/sections.js";

const commands: Section = {
  id: "commands",
  title: "Commands",
  rows: [
    { label: "New Document", detail: "cmd-n", command: "file.new" },
    { label: "Open…", detail: null, command: "file.open" },
  ],
};
const files: Section = {
  id: "files",
  title: "Recent Files",
  rows: [{ label: "main.rs", detail: "src", command: "file.open", arguments: { uri: "file:///a" } }],
};
const empty: Section = { id: "empty", title: "Empty", rows: [] };

test("sections are ordered by the setting, the others following, and empty ones are dropped", () => {
  assert.deepEqual(orderSections([commands, files, empty], ["files"]).map((s) => s.id), ["files", "commands"]);
  assert.deepEqual(orderSections([commands, files], ["missing", "commands"]).map((s) => s.id), ["commands", "files"]);
  assert.deepEqual(orderSections([commands, empty], []).map((s) => s.id), ["commands"]);
});

test("each row is a line with its action, and headings have none", () => {
  const { text, actions } = render([commands, files]);
  assert.equal(
    text,
    "# Start\n\n## Commands\n\nNew Document  cmd-n\nOpen…\n\n## Recent Files\n\nmain.rs  src\n",
  );
  assert.deepEqual(actions, [
    null, null, null, null, "file.new", "file.open",
    null, null, null, { name: "file.open", arguments: { uri: "file:///a" } },
  ]);
  assert.equal(text.split("\n").length - 1, actions.length);
});

test("no sections leave the title alone", () => {
  assert.deepEqual(render([]), { text: "# Start\n", actions: [null] });
});
