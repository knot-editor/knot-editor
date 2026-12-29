import assert from "node:assert/strict";
import { afterEach, beforeEach, mock, test } from "node:test";
import { diffs } from "@knot/diff";
import { documents } from "knot";
import * as host from "knot/testing";
import { vcs } from "../src/contract.js";
import { start } from "../src/extension.js";
import { register } from "./backend.js";

const ROOT = "file:///work";
const FILE = `${ROOT}/a.txt`;

beforeEach(async () => {
  host.reset();
  await diffs.serve({
    open: () => "diff-1",
    setSteps: () => {},
    setActions: () => {},
    setText: () => {},
    keep: () => {},
    activate: () => {},
    close: () => {},
  });
  mock.timers.enable({ apis: ["setTimeout"] });
});
afterEach(() => mock.timers.reset());

const settle = async () => {
  for (let turn = 0; turn < 8; turn += 1) await new Promise((resolve) => setImmediate(resolve));
};

/** Lets the debounce elapse and the work behind it finish. */
async function rest() {
  await settle();
  mock.timers.tick(200);
  await settle();
}

/** A backend whose baseline answers can be held, and which records what it was asked to stage and unstage. */
async function serve(answer: { text: string; staged?: string; wrote?: boolean }) {
  const calls: string[] = [];
  let held: Promise<void> | null = null;
  await start();
  const serving = await register("one", {
    repositories: () => [ROOT],
    baseline: async () => {
      await held;
      return answer;
    },
    stage: ({ text }) => {
      calls.push(`stage ${JSON.stringify(text)}`);
      return answer.wrote ?? true;
    },
    unstage: () => {
      calls.push("unstage");
      return answer.wrote ?? true;
    },
  });
  return {
    calls,
    serving,
    /** Holds the baseline answers until the returned function is called. */
    hold() {
      let release!: () => void;
      held = new Promise((resolve) => (release = resolve));
      return () => release();
    },
  };
}

/** Opens the file after the start, so its window has no editor for the gutter and blame to follow. */
async function open(text: string) {
  const id = host.addDocument({ uri: FILE, text });
  host.openWindow({ roots: [ROOT], documents: [id] });
  await host.emit({ type: "documentOpened", document: (await documents.get(id))! });
}

/** Starts a baseline fetch and leaves it waiting on the held answer. */
async function refetch() {
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await rest();
}

test("Unstage File works while the baseline is being fetched again", async () => {
  const backend = await serve({ text: "a\nb\n", staged: "a\nB\n" });
  await open("a\nB\n");
  await rest();
  const release = backend.hold();
  await refetch();

  assert.equal(await host.run("vcs.unstageFile"), "completed");
  assert.deepEqual(backend.calls, ["unstage"]);
  assert.deepEqual(host.messages(), []);
  release();
  await rest();
});

for (const [command, name] of [["vcs.stageFile", "Stage File"], ["vcs.unstageFile", "Unstage File"]]) {
  test(`${name} fails when the backend is gone`, async () => {
    const backend = await serve({ text: "a\nb\n", staged: "a\nc\n" });
    await open("a\nB\n");
    await rest();
    await backend.serving[Symbol.asyncDispose]();

    await assert.rejects(host.run(command!), /is gone/);
    assert.deepEqual(backend.calls, []);
  });
}

test("Unstage File says so when the backend had nothing to write", async () => {
  await serve({ text: "a\nb\n", wrote: false });
  await open("a\nB\n");
  await rest();

  assert.equal(await host.run("vcs.unstageFile"), "completed");
  assert.deepEqual(host.shownMessages().map((shown) => shown.text), ["Nothing to unstage."]);
});
