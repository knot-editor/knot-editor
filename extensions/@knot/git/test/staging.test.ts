import assert from "node:assert/strict";
import { test } from "node:test";
import { unstageFile } from "../src/actions.js";
import { stageFile } from "../src/staging.js";

test("staging or unstaging a path outside the repository fails", async () => {
  await assert.rejects(stageFile("file:///work/repo", "file:///work/other/a.txt", "x"), /not in the repository/);
  await assert.rejects(unstageFile("file:///work/repo", "file:///work/other/a.txt"), /not in the repository/);
});
