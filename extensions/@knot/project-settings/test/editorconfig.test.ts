import assert from "node:assert/strict";
import { test } from "node:test";
import { parseEditorConfig } from "../src/editorconfig.js";

const keys = (text: string, folder = "/work") =>
  parseEditorConfig(folder, text).writes.map(({ key, value }) => [key, value]);

test("indent_style and indent_size write insertSpaces and indentSize and turn detection off", () => {
  assert.deepEqual(keys("[*]\nindent_style = space\nindent_size = 2"), [
    ["editor.insertSpaces", true],
    ["editor.indentSize", 2],
    ["editor.detectIndentation", false],
  ]);
  assert.deepEqual(keys("[*]\nindent_style = tab"), [
    ["editor.insertSpaces", false],
    ["editor.detectIndentation", false],
  ]);
});

test("tab_width sets the tab size, and indent_size = tab follows it", () => {
  assert.deepEqual(keys("[*]\nindent_style = tab\nindent_size = 4\ntab_width = 8"), [
    ["editor.insertSpaces", false],
    ["editor.indentSize", 4],
    ["editor.tabSize", 8],
    ["editor.detectIndentation", false],
  ]);
  assert.deepEqual(keys("[*]\nindent_size = tab\ntab_width = 3"), [
    ["editor.indentSize", "tabSize"],
    ["editor.tabSize", 3],
    ["editor.detectIndentation", false],
  ]);
});

test("trailing whitespace and final newline map to files settings", () => {
  assert.deepEqual(keys("[*]\ntrim_trailing_whitespace = true\ninsert_final_newline = false"), [
    ["files.trimTrailingWhitespace", "all"],
    ["files.insertFinalNewline", false],
  ]);
  assert.deepEqual(keys("[*]\ntrim_trailing_whitespace = false"), [["files.trimTrailingWhitespace", "off"]]);
});

test("keys and values are case-insensitive and comments are skipped", () => {
  assert.deepEqual(keys("# one\n; two\n[*]\nIndent_Style = SPACE"), [
    ["editor.insertSpaces", true],
    ["editor.detectIndentation", false],
  ]);
});

test("sections become path globs", () => {
  const paths = (text: string, folder = "/work") =>
    parseEditorConfig(folder, text).writes.map(({ scope }) => scope.path);
  const one = (section: string, folder?: string) => paths(`[${section}]\ninsert_final_newline = true`, folder)[0];
  assert.equal(one("*.md"), "/work/**/*.md");
  assert.equal(one("src/*.rs"), "/work/src/*.rs");
  assert.equal(one("/src/**.rs"), "/work/src/**.rs");
  assert.equal(one("*.{js,ts}"), "/work/**/*.{js,ts}");
  assert.equal(one("[!a]*.c"), "/work/**/[!a]*.c");
  assert.equal(one("*", "/work/[x]*"), "/work/[[]x[]][*]/**/*");
});

test("later sections come after earlier ones", () => {
  const { writes } = parseEditorConfig("/w", "[*]\ninsert_final_newline = true\n[*.md]\ninsert_final_newline = false");
  assert.deepEqual(writes.map(({ scope }) => scope.path), ["/w/**/*", "/w/**/*.md"]);
});

test("a numeric range skips its section with a problem", () => {
  const { writes, problems } = parseEditorConfig("/w", "[file{1..3}.txt]\nindent_size = 2\n[*]\nindent_size = 4");
  assert.equal(writes.length, 2);
  assert.equal(problems.length, 1);
  assert.match(problems[0]!, /numeric ranges/);
});

test("bad values are problems, unknown properties and unset are ignored", () => {
  const { writes, problems } = parseEditorConfig(
    "/w",
    "root = true\n[*]\nindent_size = wide\nindent_style = tab\nend_of_line = lf\ntrim_trailing_whitespace = unset\nfoo = bar",
  );
  assert.deepEqual(writes.map(({ key }) => key), ["editor.insertSpaces", "editor.detectIndentation"]);
  assert.equal(problems.length, 1);
  assert.match(problems[0]!, /indent_size/);
});
