import assert from "node:assert/strict";
import { afterEach, beforeEach, mock, test } from "node:test";
import { diffs } from "@knot/diff";
import * as host from "knot/testing";
import { backendContract, vcs } from "../src/contract.js";
import { start } from "../src/extension.js";

const ROOT = "file:///work";
const FILE = `${ROOT}/a.txt`;

beforeEach(async () => {
  host.reset();
  await diffs.serve({
    open: () => "diff-1",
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
  const serving = await backendContract("one").serve({
    repositories: () => [ROOT],
    repositoryOf: () => null,
    baseline: async () => {
      await held;
      return answer;
    },
    status: () => ({ files: [], groups: [], ref: null }),
    discard: () => {},
    stage: ({ text }) => {
      calls.push(`stage ${JSON.stringify(text)}`);
      return answer.wrote ?? true;
    },
    unstage: () => {
      calls.push("unstage");
      return answer.wrote ?? true;
    },
    commitOptions: () => [],
    commitMessage: () => null,
    commit: () => null,
    blame: () => null, hunkActions: () => [],
  });
  await start();
  await (await vcs.client()).register("one");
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

function open(text: string) {
  const id = host.addDocument({ uri: FILE, text });
  host.openWindow({ roots: [ROOT], documents: [id] });
  return id;
}

/** Starts a baseline fetch and leaves it waiting on the held answer. */
async function refetch() {
  await (await vcs.client()).changed({ backend: "one", repository: ROOT });
  await rest();
}

test("Unstage File works while the baseline is being fetched again", async () => {
  open("a\nB\n");
  const backend = await serve({ text: "a\nb\n", staged: "a\nB\n" });
  await rest();
  const release = backend.hold();
  await refetch();

  assert.equal(await host.run("vcs.unstageFile"), "completed");
  assert.deepEqual(backend.calls, ["unstage"]);
  assert.deepEqual(host.messages(), []);
  release();
  await rest();
});

test("Stage File works while the baseline is being fetched again", async () => {
  open("a\nB\n");
  const backend = await serve({ text: "a\nb\n" });
  await rest();
  const release = backend.hold();
  await refetch();

  assert.equal(await host.run("vcs.stageFile"), "completed");
  assert.deepEqual(backend.calls, ['stage "a\\nB\\n"']);
  assert.deepEqual(host.messages(), []);
  release();
  await rest();
});

for (const [command, name] of [["vcs.stageFile", "Stage File"], ["vcs.unstageFile", "Unstage File"]]) {
  test(`${name} fails when the backend is gone`, async () => {
    open("a\nB\n");
    const backend = await serve({ text: "a\nb\n", staged: "a\nc\n" });
    await rest();
    await backend.serving[Symbol.asyncDispose]();

    await assert.rejects(host.run(command!), /is gone/);
    assert.deepEqual(backend.calls, []);
  });
}

for (const [command, name, message] of [
  ["vcs.stageFile", "Stage File", "Nothing to stage."],
  ["vcs.unstageFile", "Unstage File", "Nothing to unstage."],
]) {
  test(`${name} says so when the backend had nothing to write`, async () => {
    open("a\nB\n");
    await serve({ text: "a\nb\n", wrote: false });
    await rest();

    assert.equal(await host.run(command!), "completed");
    assert.deepEqual(host.shownMessages().map((shown) => shown.text), [message]);
  });
}
