import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as host from "knot/testing";
import { workspace } from "../src/contract.js";
import { start } from "../src/extension.js";

const ROOT = "file:///work/app";
let window: ReturnType<typeof host.openWindow>;

/** Opens the file in a new tab and reports it as active. */
async function activate(uri: string) {
  const id = host.addDocument({ uri });
  host.present(window, id);
  const tabs = host.documentsIn(window).length;
  await host.emit({
    type: "activeTargetChanged",
    activeWindow: window,
    activeTarget: host.tabTarget(window, tabs - 1),
  });
}

async function rows() {
  return (await workspace.client()).files("");
}

async function labels() {
  return (await rows()).map((row) => row.id.replace(`${ROOT}/`, ""));
}

beforeEach(async () => {
  host.reset();
  for (const name of ["a.ts", "b.ts", "c.ts", "src/button.ts"]) host.seedFile(`${ROOT}/${name}`, name);
  host.seedFile("file:///elsewhere/a.ts", "outside");
  window = host.openWindow({ roots: [ROOT] });
  await start();
});

test("an empty query lists recent files first, without the current one", async () => {
  await activate(`${ROOT}/b.ts`);
  await activate(`${ROOT}/c.ts`);
  await activate(`${ROOT}/a.ts`);

  const empty = await labels();
  assert.deepEqual(empty?.slice(0, 2), ["c.ts", "b.ts"]);
  assert.equal(empty?.filter((id) => id === "a.ts").length, 1);
});

test("files outside the roots are not listed", async () => {
  await activate("file:///elsewhere/a.ts");
  await activate(`${ROOT}/b.ts`);
  await activate(`${ROOT}/c.ts`);

  const empty = await labels();
  assert.equal(empty?.includes("file:///elsewhere/a.ts"), false);
  assert.equal(empty?.[0], "b.ts");
});

test("a recent file that no longer exists is not listed", async () => {
  await activate(`${ROOT}/b.ts`);
  await activate(`${ROOT}/c.ts`);
  await activate(`${ROOT}/a.ts`);
  host.removeFile(`${ROOT}/b.ts`);

  const empty = await labels();
  assert.equal(empty?.includes("b.ts"), false);
  assert.equal(empty?.[0], "c.ts");
});

test("a recent file is shown by its decoded name", async () => {
  host.seedFile(`${ROOT}/handler%20copy.ts`, "copy");
  await activate(`${ROOT}/handler%20copy.ts`);
  await activate(`${ROOT}/a.ts`);

  const row = (await rows()).find((row) => row.id.endsWith("handler%20copy.ts"));
  assert.equal(row?.label, "handler copy.ts");
});
