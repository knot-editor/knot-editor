import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { processes } from "knot";
import { vcs } from "@knot/vcs";
import * as host from "knot/testing";
import { changed, changeIndex } from "../src/operation.js";
import { watch } from "../src/watch.js";

let refreshes = 0;
/** The git directory and the common one that `git rev-parse` names. */
let directories: [string, string] = ["", ""];

beforeEach(async () => {
  host.reset();
  refreshes = 0;
  running = async () => {};
  await vcs.serve({
    register: () => ({ [Symbol.asyncDispose]: async () => {} }),
    changed: () => void (refreshes += 1),
    statusChanged: () => {},
    repositoriesChanged: () => {},
    log: () => {},
    trace: () => {},
    busy: () => {},
    ...{ backends: () => [] },
  });
});

/** What running `git` does before it exits. */
let running: () => Promise<void> = async () => {};

Object.assign(processes, {
  run: async () => {
    // A process does nothing before the call that starts it returns.
    await Promise.resolve();
    await running();
    return { exitCode: 0, stdout: `${directories.join("\n")}\n`, stderr: "" };
  },
});

/** Watches the repository at `root`, whose git directories are the paths `own` and `common`. */
async function watching(root: string, own: string, common = own) {
  directories = [own, common];
  for (const directory of new Set([own, common])) {
    host.seedFile(`file://${directory}/HEAD`, "ref: refs/heads/main");
    host.seedFile(`file://${directory}/index`, "0");
  }
  host.seedFile(`file://${common}/refs/heads/main`, "0");
  host.seedFile(`file://${root}/a.txt`, "a");
  await watch(`file://${root}`);
}

/** The refreshes that a batch of `paths` reported for `directory` causes. */
async function report(directory: string, ...paths: string[]) {
  const before = refreshes;
  host.notifyWatchers(`file://${directory}`, paths.map((path) => `file://${path}`));
  await new Promise((resolve) => setTimeout(resolve, 10));
  return refreshes - before;
}

test("the index as an operation left it is not reported again, and a later write is", async () => {
  await watching("/one", "/one/.git");
  assert.equal(await report("/one/.git", "/one/.git/index"), 1);

  host.seedFile("file:///one/.git/index", "1");
  await changed("file:///one");
  assert.equal(refreshes, 2);
  assert.equal(await report("/one/.git", "/one/.git/index.lock", "/one/.git/index"), 0);

  host.seedFile("file:///one/.git/index", "2");
  assert.equal(await report("/one/.git", "/one/.git/index"), 1);
});

test("an index write reported before the operation's git exits is not reported again", async () => {
  await watching("/early", "/early/.git");
  running = async () => {
    host.seedFile("file:///early/.git/index", "1");
    assert.equal(await report("/early/.git", "/early/.git/index.lock", "/early/.git/index"), 0);
  };
  await changeIndex("file:///early", ["add", "a.txt"]);
  assert.equal(await report("/early/.git"), 0);
  assert.equal(refreshes, 1);

  host.seedFile("file:///early/.git/index", "2");
  assert.equal(await report("/early/.git", "/early/.git/index"), 1);
});

test("a batch that names more than the index is reported", async () => {
  await watching("/two", "/two/.git");
  await changed("file:///two");
  assert.equal(await report("/two/.git", "/two/.git/index"), 0);
  assert.equal(await report("/two/.git", "/two/.git/index", "/two/.git/HEAD"), 1);
  assert.equal(await report("/two/.git", "/two/.git/index", "/two/.git/packed-refs"), 1);
  assert.equal(await report("/two/.git", "/two/.git"), 1);
  assert.equal(await report("/two/.git/refs", "/two/.git/refs/heads/index"), 1);
});

test("a worktree's own index is the one in its git directory", async () => {
  await watching("/tree", "/main/.git/worktrees/tree", "/main/.git");
  await changed("file:///tree");
  assert.equal(await report("/main/.git/worktrees/tree", "/main/.git/worktrees/tree/index"), 0);
  assert.equal(await report("/main/.git", "/main/.git/index"), 1);
});

test("a path the watcher escapes differently is still the index", async () => {
  directories = ["/a@b/.git", "/a@b/.git"];
  host.seedFile("file:///a%40b/.git/index", "0");
  host.seedFile("file:///a%40b/.git/refs/heads/main", "0");
  host.seedFile("file:///a%40b/a.txt", "a");
  await watch("file:///a%40b");
  await changed("file:///a%40b");
  assert.equal(await report("/a%40b/.git", "/a@b/.git/index"), 0);
});
