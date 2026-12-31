import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeEach, test } from "node:test";
import { processes } from "knot";
import { vcs } from "@knot/vcs";
import * as host from "knot/testing";
import { git } from "../src/git.js";
import "./isolateGit.js";

beforeEach(() => host.reset());

Object.assign(processes, {
  run: async (options: { args: string[]; cwd: string }) => {
    const done = spawnSync("git", options.args, { cwd: options.cwd, encoding: "utf8" });
    return { exitCode: done.status, stdout: done.stdout, stderr: done.stderr };
  },
});

test("each fork is traced with its duration, then tallied once git goes quiet", async () => {
  const traced: string[] = [];
  await vcs.serve({
    register: () => ({ [Symbol.asyncDispose]: async () => {} }),
    changed: () => {},
    statusChanged: () => {},
    repositoriesChanged: () => {},
    log: () => {},
    trace: ({ message }) => void traced.push(message),
    busy: () => {},
    ...{ backends: () => [] },
  });
  const work = mkdtempSync(join(tmpdir(), "knot-forks-"));
  execFileSync("git", ["init", "-b", "main", work]);
  await git(work, ["status", "--porcelain"]);
  await git(work, ["status", "--porcelain"]);
  await git(work, ["rev-parse", "HEAD"]);
  assert.equal(traced.filter((line) => /^fork git .*\(\d+ ms\)$/.test(line)).length, 3);
  await new Promise((resolve) => setTimeout(resolve, 1200));
  assert.ok(traced.includes("3 git forks: status×2 rev-parse×1"), traced.join("\n"));
});
