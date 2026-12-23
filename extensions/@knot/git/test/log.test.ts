import assert from "node:assert/strict";
import { test } from "node:test";
import { parseDetails, parseLog, parseRefs, pending } from "../src/log.js";

const commit = (id: string, ...parents: string[]) => ({ id, parents, author: "", email: "", date: 0, summary: "" });

test("refs are named by kind, and tags name the commit they lead to", () => {
  const output = [
    " \0refs/heads/fix/a\0\0commit\0c1\0\0",
    "*\0refs/heads/main\0\0commit\0c2\0\0",
    " \0refs/remotes/origin/HEAD\0refs/remotes/origin/main\0commit\0c2\0\0",
    " \0refs/remotes/origin/main\0\0commit\0c2\0\0",
    " \0refs/tags/light\0\0commit\0c1\0\0",
    " \0refs/tags/v1\0\0tag\0t1\0commit\0c1",
    " \0refs/tags/blob\0\0blob\0b1\0\0",
    "",
  ].join("\n");
  const { current, refs } = parseRefs(output);
  assert.equal(current?.id, "refs/heads/main");
  assert.deepEqual(
    refs.map(({ name, kind, commit }) => [name, kind, commit]),
    [
      ["fix/a", "branch", "c1"],
      ["main", "branch", "c2"],
      ["origin/main", "remote", "c2"],
      ["light", "tag", "c1"],
      ["v1", "tag", "c1"],
    ],
  );
});

test("commits are read with all their parents, and empty fields are kept", () => {
  assert.deepEqual(parseLog("file:///work", ""), []);
  assert.deepEqual(parseLog("file:///work", ["c3", "c1 c2", "Ann", "ann@example.com", "100", "Merge", "c1", "", "Bob", "", "50", "", ""].join("\0")), [
    { id: "c3", parents: ["c1", "c2"], author: "Ann", email: "ann@example.com", date: 100000, summary: "Merge" },
    { id: "c1", parents: [], author: "Bob", email: "", date: 50000, summary: "" },
  ]);
});

test("a commit of a followed file has the name it gave the file", () => {
  const fields = (id: string) => [id, "", "Ann", "", "50", ""];
  assert.deepEqual(
    parseLog("file:///work", [...fields("c2"), "\nb c.txt", ...fields("c1"), "\na.txt", ""].join("\0")).map(({ id, file }) => [id, file]),
    [["c2", "file:///work/b%20c.txt"], ["c1", "file:///work/a.txt"]],
  );
});

test("a page leaves the tips and parents it did not list", () => {
  assert.deepEqual(pending(["d", "x"], [commit("d", "b", "c"), commit("c", "a")]), ["x", "b", "a"]);
  assert.deepEqual(pending(["b"], [commit("b", "a"), commit("a")]), []);
});

test("details name the first parent and each file, with the old path of a rename only", () => {
  const files = ["\nM", "a b.txt", "A", "new", "D", "gone", "T", "link", "R090", "old", "dir/renamed", "C100", "from", "copy", ""];
  assert.deepEqual(parseDetails("file:///work", ["p1 p2", "Subject\n\nBody\n", "", ...files].join("\0")), {
    message: "Subject\n\nBody",
    parent: "p1",
    files: [
      { file: "file:///work/a%20b.txt", status: "modified" },
      { file: "file:///work/new", status: "added" },
      { file: "file:///work/gone", status: "deleted" },
      { file: "file:///work/link", status: "modified" },
      { file: "file:///work/dir/renamed", status: "renamed", oldFile: "file:///work/old" },
      { file: "file:///work/copy", status: "added" },
    ],
  });
  assert.deepEqual(parseDetails("file:///work", "\0Empty\n\0\0"), { message: "Empty", parent: null, files: [] });
});
