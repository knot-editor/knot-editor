import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeEach, test } from "node:test";
import { pathToFileURL } from "node:url";
import { processes } from "knot";
import { vcs } from "@knot/vcs";
import * as host from "knot/testing";
import { baseline } from "../src/baseline.js";

/** The subcommand of every `git` the package ran. */
let forks: string[] = [];

beforeEach(async () => {
  host.reset();
  forks = [];
  // Every fork is traced to it.
  await vcs.serve({
    register: () => ({ [Symbol.asyncDispose]: async () => {} }),
    changed: () => {},
    statusChanged: () => {},
    repositoriesChanged: () => {},
    log: () => {},
    trace: () => {},
    busy: () => {},
    ...{ backends: () => [] },
  });
});

const gitEnv = {
  ...process.env,
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_OPTIONAL_LOCKS: "0",
};

// Runs the real `git` for the package's calls, side by side as the host does.
Object.assign(processes, {
  run: (options: { args: string[]; cwd: string }) => {
    forks.push(options.args.find((arg) => !arg.startsWith("-"))!);
    return new Promise((resolve) => {
      execFile("git", options.args, { cwd: new URL(options.cwd), env: gitEnv }, (error, stdout, stderr) =>
        resolve({ exitCode: error === null ? 0 : Number(error.code), stdout, stderr }),
      );
    });
  },
});

/** A repository whose HEAD holds `old.txt`, and its root's URI. */
function repository() {
  const work = mkdtempSync(join(tmpdir(), "knot-baseline-"));
  const sh = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.com", ...args], {
      cwd: work,
      env: gitEnv,
    });
  sh("init", "-q", "-b", "main");
  writeFileSync(join(work, "old.txt"), "a\nb\nc\n");
  sh("add", "old.txt");
  sh("commit", "-q", "-m", "first");
  return { work, sh, root: pathToFileURL(work).href };
}

const count = (name: string) => forks.filter((fork) => fork === name).length;

test("untracked files have no baseline and cost no status", async () => {
  const { work, root } = repository();
  const names = ["a.txt", "b.txt", "c.txt", "d.txt"];
  for (const name of names) writeFileSync(join(work, name), "x\n");
  const found = await Promise.all(names.map((name) => baseline(root, `${root}/${name}`)));
  assert.deepEqual(found, [null, null, null, null]);
  assert.equal(count("status"), 0);
  assert.equal(forks.length, 8);
});

test("files added together share the status that looks for their renames", async () => {
  const { work, sh, root } = repository();
  const names = ["1", "2", "3", "4", "5", "6"].map((name) => `${name}.txt`);
  for (const name of names) writeFileSync(join(work, name), `${name}\n`);
  sh("mv", "old.txt", "new.txt");
  sh("add", ...names);
  const found = await Promise.all([...names, "new.txt"].map((name) => baseline(root, `${root}/${name}`)));
  assert.deepEqual(found.slice(0, -1), names.map((name) => ({ text: "", staged: `${name}\n` })));
  assert.deepEqual(found.at(-1), { text: "a\nb\nc\n" });
  assert.ok(count("status") < names.length, `${count("status")} statuses`);
});

test("a rename staged after a baseline was read is found", async () => {
  const { work, sh, root } = repository();
  writeFileSync(join(work, "added.txt"), "x\n");
  sh("add", "added.txt");
  assert.deepEqual(await baseline(root, `${root}/added.txt`), { text: "", staged: "x\n" });
  sh("mv", "old.txt", "new.txt");
  assert.deepEqual(await baseline(root, `${root}/new.txt`), { text: "a\nb\nc\n" });
});
