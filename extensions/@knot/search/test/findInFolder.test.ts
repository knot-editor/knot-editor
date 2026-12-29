import assert from "node:assert/strict";
import { test } from "node:test";
import * as host from "knot/testing";
import { start } from "../src/extension.js";
import { FIND_IN_FOLDER_COMMAND, folderGlob, folderRoot } from "../src/findInFolder.js";

const ROOT = "file:///work/app";
const OTHER = "file:///work/lib";

test("a folder's glob is its decoded path below the root, and the root's is empty", () => {
  assert.equal(folderGlob(ROOT, `${ROOT}/src/my%20app`), "src/my app/**");
  assert.equal(folderGlob(ROOT, ROOT), "");
});

test("only the root holding the folder is searched, and a folder outside the roots has none", () => {
  assert.equal(folderRoot([ROOT, OTHER], `${OTHER}/src`), OTHER);
  assert.equal(folderRoot([ROOT, OTHER], ROOT), ROOT);
  assert.equal(folderRoot([ROOT], `${ROOT}lication/src`), undefined);
});

test("the folder menu offers it", async () => {
  host.reset();
  await start();
  const item = host.menuItems("resource").find((candidate) => candidate.command === FIND_IN_FOLDER_COMMAND);
  assert.deepEqual(item?.when, ["!resource:file"]);
});
