import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeEach, test } from "node:test";
import { pathToFileURL } from "node:url";
import { processes, uris } from "knot";
import { vcs } from "@knot/vcs";
import * as host from "knot/testing";
import { registerActions } from "../src/actions.js";
import "./isolateGit.js";

/** The Git commands that changed a repository, as the output logs them. */
let logged: string[] = [];

// Runs the real `git` for the package's calls, which the fake host does not.
Object.assign(processes, {
  run: async (options: { args: string[]; cwd: string }) => {
    const cwd = options.cwd.startsWith("file:") ? uris.path(options.cwd) : options.cwd;
    const done = spawnSync("git", options.args, { cwd, encoding: "utf8" });
    return { exitCode: done.status, stdout: done.stdout, stderr: done.stderr };
  },
});

beforeEach(async () => {
  host.reset();
  host.openWindow();
  logged = [];
  await vcs.serve({
    register: () => ({ [Symbol.asyncDispose]: async () => {} }),
    changed: () => {},
    statusChanged: () => {},
    repositoriesChanged: () => {},
    log: ({ command }) => void logged.push(command),
    trace: () => {},
    busy: () => {},
    ...{ backends: () => [] },
  });
  await registerActions();
});

const sh = (cwd: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.com", ...args], { cwd, encoding: "utf8" });

/** A repository with `s.txt` staged, `a.txt`, `src/b.txt`, and `src/c.txt` edited, and `new.txt` untracked. */
function repository() {
  const work = realpathSync(mkdtempSync(join(tmpdir(), "knot-actions-")));
  const write = (text: string, ...names: string[]) => names.forEach((name) => writeFileSync(join(work, name), text));
  mkdirSync(join(work, "src"));
  sh(work, "init", "-q", "-b", "main");
  write("old\n", "a.txt", "s.txt", "src/b.txt", "src/c.txt");
  sh(work, "add", ".");
  sh(work, "commit", "-q", "-m", "base");
  write("new\n", "s.txt");
  sh(work, "add", "s.txt");
  write("new\n", "a.txt", "src/b.txt", "src/c.txt", "new.txt");
  const root = pathToFileURL(work).href;
  return {
    work,
    /** The arguments of the row of `name` in `group`; an empty name is the group's header. */
    row: (group: string, name: string) => ({ repository: root, group, path: name === "" ? root : uris.join(root, name) }),
    status: () => sh(work, "status", "--porcelain", "--untracked-files=all").split("\n").filter((line) => line !== ""),
    text: (name: string) => readFileSync(join(work, name), "utf8"),
  };
}

const questions = () => host.prompts().map(({ options }) => options as { title: string; message: string; confirmLabel: string });

test("Stage takes files and folders of several groups in one call, and a nested file once", async () => {
  const { row, status } = repository();
  await host.run("git.stage", { arguments: [row("unstaged", "src"), row("unstaged", "src/b.txt"), row("untracked", "new.txt")] });
  assert.deepEqual(status(), [" M a.txt", "A  new.txt", "M  s.txt", "M  src/b.txt", "M  src/c.txt"]);
  assert.equal(logged.length, 1);
  assert.deepEqual(host.shownMessages().map(({ text }) => text), ["Staged 3 files."]);
});

test("a folder and a header act only on the files of their own group", async () => {
  const { work, row, status } = repository();
  sh(work, "add", "src/b.txt");
  await host.run("git.unstage", { arguments: [row("staged", "src"), row("unstaged", "")] });
  // The Unstaged header names no staged file, and `s.txt` is not in `src`; the
  // header's own files are not staged, so unstaging them changes nothing.
  assert.deepEqual(status(), [" M a.txt", "M  s.txt", " M src/b.txt", " M src/c.txt", "?? new.txt"]);
});

test("the rows of several repositories run one call in each, and one message", async () => {
  const [one, two] = [repository(), repository()];
  await host.run("git.stage", { arguments: [one.row("unstaged", "a.txt"), two.row("unstaged", ""), one.row("untracked", "")] });
  assert.deepEqual(one.status(), ["M  a.txt", "A  new.txt", "M  s.txt", " M src/b.txt", " M src/c.txt"]);
  assert.deepEqual(two.status(), ["M  a.txt", "M  s.txt", "M  src/b.txt", "M  src/c.txt", "?? new.txt"]);
  assert.equal(logged.length, 2);
  assert.deepEqual(host.shownMessages().map(({ text }) => text), ["Staged 5 files."]);
});

test("Discard asks once for every repository and group, and says what it deletes", async () => {
  const [one, two] = [repository(), repository()];
  const rows = [one.row("unstaged", "src"), one.row("untracked", "new.txt"), two.row("unstaged", "a.txt")];
  host.answer("showConfirmation", { kind: "dismissed" });
  await host.run("git.discard", { arguments: rows });
  assert.equal(one.text("src/b.txt"), "new\n");
  assert.deepEqual(logged, []);

  host.answer("showConfirmation", { kind: "confirmed" });
  await host.run("git.discard", { arguments: rows });
  assert.deepEqual(one.status(), [" M a.txt", "M  s.txt"]);
  assert.equal(existsSync(join(one.work, "new.txt")), false);
  assert.deepEqual(two.status(), ["M  s.txt", " M src/b.txt", " M src/c.txt", "?? new.txt"]);
  assert.equal(questions().length, 2);
  const { title, message, confirmLabel } = questions()[1]!;
  assert.deepEqual([title, message, confirmLabel], [
    "Discard changes of 4 files?",
    "1 of them is untracked and will be deleted. This cannot be undone.",
    "Discard",
  ]);
});

test("Discard of untracked files alone asks to delete them", async () => {
  const { row } = repository();
  host.answer("showConfirmation", { kind: "dismissed" });
  await host.run("git.discard", { arguments: [row("untracked", "new.txt")] });
  assert.deepEqual([questions()[0]!.title, questions()[0]!.confirmLabel], ["Delete new.txt?", "Delete"]);
});

test("Discard Including Staged counts a file of both groups once", async () => {
  const { work, row, status } = repository();
  writeFileSync(join(work, "s.txt"), "newer\n");
  host.answer("showConfirmation", { kind: "confirmed" });
  await host.run("git.discardWithStaged", { arguments: [row("staged", "s.txt"), row("unstaged", "s.txt")] });
  assert.equal(questions()[0]!.title, "Discard s.txt?");
  assert.deepEqual(status(), [" M a.txt", " M src/b.txt", " M src/c.txt", "?? new.txt"]);
});

test("a repository that fails does not keep the others from staging", async () => {
  const [one, two] = [repository(), repository()];
  writeFileSync(join(one.work, ".git", "index.lock"), "");
  await assert.rejects(host.run("git.stage", { arguments: [one.row("unstaged", "a.txt"), two.row("unstaged", "a.txt")] }), /git add failed/);
  assert.ok(two.status().includes("M  a.txt"));
});
