import assert from "node:assert/strict";
import { test } from "node:test";
import { candidates, sourcesFor, wordsOf } from "../src/index.js";

const source = (title: string, ...words: string[]) =>
  ({ title, words: new Map(words.map((word) => [word, words.filter((other) => other === word).length])) });

const labels = (items: { label: string }[]) => items.map((item) => item.label);

test("short words are left out of a line", () => {
  assert.deepEqual(wordsOf("ab Apple, é_1 (bee)"), ["Apple", "é_1", "bee"]);
});

test("words of the current document come first, and only the others name their document", () => {
  const items = candidates([source("a.rs", "alpha", "alpine"), source("b.rs", "alphabet", "alpha")], "al", null);
  assert.deepEqual(items.map((item) => [item.label, item.kind, item.detail]), [
    ["alpha", "word", undefined],
    ["alpine", "word", undefined],
    ["alphabet", "word", "b.rs"],
  ]);
});

test("the first character of the prefix is matched ignoring case", () => {
  assert.deepEqual(labels(candidates([source("a", "Apple", "apricot", "bee")], "a", null)), ["Apple", "apricot"]);
});

test("the word being typed is a candidate only when it occurs elsewhere", () => {
  assert.deepEqual(labels(candidates([source("a", "foobar", "foo")], "fo", "foo")), ["foobar"]);
  assert.deepEqual(labels(candidates([source("a", "foo", "foo")], "fo", "foo")), ["foo"]);
  assert.deepEqual(labels(candidates([source("a", "foo"), source("b", "foo")], "fo", "foo")), ["foo"]);
});

test("scope current ignores other documents and all reads every language", () => {
  const document = (language: string | null) => ({ info: { language } });
  const [rust, other, python] = [document("rust"), document("rust"), document("python")];
  const open = [other, rust, python];
  assert.deepEqual(sourcesFor(rust, open, "current"), [rust]);
  assert.deepEqual(sourcesFor(rust, open, "language"), [rust, other]);
  assert.deepEqual(sourcesFor(rust, open, "all"), [rust, other, python]);
});
