import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { history } from "knot";
import * as host from "knot/testing";
import { OPEN_FILE, welcomeRows } from "../src/welcomeSection.js";

const ROOT = "file:///work/app";

beforeEach(() => {
  host.reset();
  host.seedFile(`${ROOT}/a.ts`, "a");
  host.seedFile(`${ROOT}/src/b.ts`, "b");
  host.seedFile("file:///elsewhere/c.ts", "c");
});

test("the rows are the existing recent files of the roots, newest first, with their folder", async () => {
  for (const uri of [`${ROOT}/a.ts`, "file:///elsewhere/c.ts", `${ROOT}/src/b.ts`, `${ROOT}/gone.ts`]) {
    await history.record("recent-files", uri);
  }
  assert.deepEqual(await welcomeRows([ROOT], 5), [
    { label: "b.ts", detail: "src", icon: { file: "b.ts" }, command: OPEN_FILE, arguments: { uri: `${ROOT}/src/b.ts` } },
    { label: "a.ts", detail: null, icon: { file: "a.ts" }, command: OPEN_FILE, arguments: { uri: `${ROOT}/a.ts` } },
  ]);
});

test("a window without roots has no rows", async () => {
  await history.record("recent-files", `${ROOT}/a.ts`);
  assert.deepEqual(await welcomeRows([], 5), []);
});

test("the limit caps the rows", async () => {
  for (const uri of [`${ROOT}/a.ts`, `${ROOT}/src/b.ts`]) await history.record("recent-files", uri);
  assert.deepEqual((await welcomeRows([ROOT], 1)).map((row) => row.label), ["b.ts"]);
});
