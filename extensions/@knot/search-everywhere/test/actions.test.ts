import assert from "node:assert/strict";
import { test } from "node:test";
import type { CommandInfo } from "knot";
import { candidates, offered, rankedRows } from "../src/actions.js";

function command(name: string, title: string, keywords: string[] = [], key: string | null = null): CommandInfo {
  return { name, title, keywords, key, description: null } as unknown as CommandInfo;
}

const match = (index: number) => ({ index, ranges: [[0, 2]] as [number, number][] });

test("the candidates are every title, then every name, then every keyword", () => {
  assert.deepEqual(candidates([command("a.one", "One", ["uno"]), command("a.two", "Two")]), [
    "One", "Two", "a.one", "a.two", "uno",
  ]);
});

test("a command has one row, from its best match, and only a title match highlights", () => {
  const commands = [command("demo.discard", "Discard", ["revert"]), command("demo.revert", "Revert File")];
  const rows = rankedRows(commands, [match(1), match(4), match(3)]);
  assert.deepEqual(rows.map((row) => [row.label, row.labelMatches]), [["Revert File", [[0, 2]]], ["Discard", []]]);
});

test("a match on the name alone lists the command", () => {
  const rows = rankedRows([command("demo.frobnicate", "Tidy Up")], [match(1)]);
  assert.deepEqual(rows.map((row) => [row.label, row.labelMatches]), [["Tidy Up", []]]);
});

test("a row shows the command's key, and the pickers are not offered", () => {
  const all = [command("demo.copy", "Copy It", [], "⌘C"), command("workbench.show-command-palette", "Show Command Palette")];
  assert.deepEqual(offered(all).map((entry) => entry.name), ["demo.copy"]);
  assert.equal(rankedRows(offered(all), [match(0)])[0]?.hint, "⌘C");
});
