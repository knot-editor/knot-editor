import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeEach, test } from "node:test";
import { commands, processes } from "knot";
import { vcs } from "@knot/vcs";
import * as host from "knot/testing";
import { fetch, outgoing, pull, push } from "../src/remotes.js";
import "./isolateGit.js";

beforeEach(() => host.reset());

// Runs the real `git` for the package's calls, which the fake host does not.
Object.assign(processes, {
  run: async (options: { args: string[]; cwd: string; env?: Record<string, string | null> }) => {
    const env = { ...process.env } as Record<string, string | undefined>;
    for (const [key, value] of Object.entries(options.env ?? {})) env[key] = value ?? undefined;
    const done = spawnSync("git", options.args, { cwd: options.cwd, env, encoding: "utf8" });
    return { exitCode: done.status, stdout: done.stdout, stderr: done.stderr };
  },
});

const sh = (cwd: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.com", ...args], { cwd });

function repository() {
  const root = mkdtempSync(join(tmpdir(), "knot-push-"));
  const remote = join(root, "remote.git");
  const work = join(root, "work");
  execFileSync("git", ["init", "--bare", "-b", "main", remote]);
  execFileSync("git", ["init", "-b", "main", work]);
  sh(work, "remote", "add", "origin", remote);
  return work;
}

function commit(work: string, name: string) {
  writeFileSync(join(work, name), name);
  sh(work, "add", name);
  sh(work, "commit", "-m", `add ${name}`);
}

/** Serves an `@knot/vcs` that only logs; returns what it logged. */
async function serveVcs() {
  const logged: string[] = [];
  await vcs.serve({
    register: () => ({ [Symbol.asyncDispose]: async () => {} }),
    changed: () => {},
    statusChanged: () => {},
    repositoriesChanged: () => {},
    log: ({ command, output }) => void logged.push(`${command}\n${output}`),
    trace: () => {},
    busy: () => {},
    // The host serves the contract's whole method list, which the package's declaration omits.
    ...{ backends: () => [] },
  });
  return logged;
}

test("outgoing counts the commits not on the remote, both before and after the upstream is set", async () => {
  const logged = await serveVcs();
  const work = repository();
  commit(work, "a.txt");
  commit(work, "b.txt");
  assert.equal(await outgoing(work, ["HEAD", "--not", "--remotes=origin"]), 2);
  assert.match(logged[0] ?? "", /add b\.txt[\s\S]*add a\.txt[\s\S]*a\.txt \| 1 \+/);
  sh(work, "push", "-u", "origin", "HEAD");
  logged.length = 0;
  assert.equal(await outgoing(work, ["@{u}..HEAD"]), 0);
  assert.deepEqual(logged, []);
  commit(work, "c.txt");
  assert.equal(await outgoing(work, ["@{u}..HEAD"]), 1);
});

test("a failed push, pull, or fetch reaches the system; the refusals before it don't", async () => {
  await serveVcs();
  host.openWindow({ roots: [] });
  const work = repository();
  commit(work, "a.txt");
  await push(work);
  assert.match(host.messages().at(-1) ?? "", /^Saving the modified files failed/);
  await commands.register("file.save-all", async () => {});
  sh(work, "remote", "remove", "origin");
  await push(work);
  assert.equal(host.messages().at(-1), "There is no remote to push to.");
  assert.deepEqual(host.systemNotices(), []);

  sh(work, "remote", "add", "origin", join(work, "missing.git"));
  for (const [index, operation] of [push, pull, fetch].entries()) {
    await operation(work);
    assert.equal(host.systemNotices().length, index + 1);
  }
});
