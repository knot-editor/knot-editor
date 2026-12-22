import assert from "node:assert/strict";
import { test } from "node:test";
import { orderSections, projectItem, RUN, treeItems } from "../src/sections.js";
import type { Section } from "../src/sections.js";

const commands: Section = {
  id: "commands",
  title: "Commands",
  rows: [
    { label: "New Document", description: "Create one", key: "cmd-n", icon: "file", command: "file.new" },
    { label: "Open…", description: null, key: null, command: "file.open", arguments: { a: 1 } },
  ],
};
const files: Section = { id: "files", title: "Recent Files", rows: [{ label: "a", description: null, key: null, command: "x" }] };
const empty: Section = { id: "empty", title: "Empty", rows: [] };

test("sections are ordered by the setting, the others following, and empty ones are dropped", () => {
  assert.deepEqual(orderSections([commands, files, empty], ["files"]).map((s) => s.id), ["files", "commands"]);
  assert.deepEqual(orderSections([commands, files], ["missing", "commands"]).map((s) => s.id), ["commands", "files"]);
  assert.deepEqual(orderSections([commands, empty], []).map((s) => s.id), ["commands"]);
});

test("the roots are expanded groups, and a group's rows run their command", () => {
  assert.deepEqual(
    treeItems([commands, files], null).map((item) => [item.id, item.label, item.kind]),
    [["commands", "Commands", "group"], ["files", "Recent Files", "group"]],
  );
  const [first, second] = treeItems([commands], "commands");
  assert.deepEqual(
    [first!.label, first!.description, first!.keys, first!.icon, first!.iconColor, first!.command],
    ["New Document", "Create one", "cmd-n", "file", "text.accent", RUN],
  );
  assert.deepEqual(first!.arguments, { command: "file.new", arguments: null });
  assert.deepEqual(second!.arguments, { command: "file.open", arguments: { a: 1 } });
  assert.deepEqual(treeItems([commands], "missing"), []);
});

test("a row's pills become the item's pills", () => {
  const pills = [{ text: "KN", color: "#123456" }];
  const [item] = treeItems([{ id: "p", title: "P", rows: [{ label: "x", description: null, key: null, pills, command: "c" }] }], "p");
  assert.deepEqual(item!.pills, pills);
  assert.deepEqual(treeItems([commands], "commands")[0]!.pills, []);
});

test("the project row names the first root's folder with its path, under its own group", () => {
  assert.equal(projectItem([]), null);
  const project = projectItem(["file:///Users/me/My%20Project/"])!;
  assert.deepEqual(
    [project.label, project.description, project.bold, project.selectable],
    ["My Project", "/Users/me/My Project", true, false],
  );
  const ids = (items: { id: string }[]) => items.map((item) => item.id);
  assert.deepEqual(ids(treeItems([commands], null, project)), ["project", "commands"]);
  assert.deepEqual(ids(treeItems([commands], "project", project)), ["project/root"]);
  assert.deepEqual(ids(treeItems([commands], null)), ["commands"]);
});
