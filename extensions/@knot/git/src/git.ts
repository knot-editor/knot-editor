// Running Git. Every call sets GIT_OPTIONAL_LOCKS=0 so that reading never
// takes the index lock a user's own command may need, and clears the
// variables that would point Git at another repository than the directory.
// Commands that may reach a remote add GIT_TERMINAL_PROMPT=0, so a missing
// credential fails instead of waiting for a terminal that is not there.
// Each fork is traced with its duration, and a tally of them follows each
// burst, under the `vcs.debug` setting.
// Paths are literal pathspecs unless the caller sets GIT_LITERAL_PATHSPECS=0,
// which `git stash -u` needs to clean the untracked files it saved.
import { processes } from "knot";
import { vcs } from "@knot/vcs";

export type Output = { readonly exitCode: number | null; readonly stdout: string; readonly stderr: string };

/**
 * Runs `git` in the directory `cwd`, feeding `stdin` when given. Resolves null
 * when the directory does not exist; rejects `ProgramNotFound` when Git is not
 * installed.
 */
export async function git(
  cwd: string,
  args: readonly string[],
  stdin?: string,
  env: Readonly<Record<string, string>> = {},
): Promise<Output | null> {
  const started = Date.now();
  try {
    const { exitCode, stdout, stderr } = await processes.run({
      command: "git",
      args: env.GIT_LITERAL_PATHSPECS === "0" ? args : ["--literal-pathspecs", ...args],
      cwd,
      ...(stdin === undefined ? {} : { stdin }),
      env: { GIT_OPTIONAL_LOCKS: "0", GIT_DIR: null, GIT_WORK_TREE: null, GIT_INDEX_FILE: null, ...env },
    });
    recordFork(cwd, args, started);
    return { exitCode, stdout, stderr };
  } catch (error) {
    if ((error as { code?: string }).code === "WorkingDirectoryNotFound") return null;
    throw error;
  }
}

const QUIET_MS = 1000;
const bursts = new Map<string, { counts: Map<string, number>; timer: ReturnType<typeof setTimeout> }>();

const subcommand = (args: readonly string[]) => args.find((arg) => !arg.startsWith("-")) ?? "git";

/** Sends a debug line about `cwd`; the Version Control output drops it unless `vcs.debug` is on. */
async function trace(cwd: string, message: string) {
  await (await vcs.client()).trace({ backend: "git", repository: cwd, message }).catch(() => {});
}

/**
 * Traces one fork (arguments and duration) and adds it to the tally of its
 * directory, which is traced once no `git` has run there for a second: the
 * forks of one action, such as a refresh, land together.
 */
export function recordFork(cwd: string, args: readonly string[], started: number) {
  void trace(cwd, `fork git ${args.map(quoted).join(" ")} (${Math.round(Date.now() - started)} ms)`);
  const burst = bursts.get(cwd) ?? { counts: new Map(), timer: undefined as never };
  clearTimeout(burst.timer);
  const name = subcommand(args);
  burst.counts.set(name, (burst.counts.get(name) ?? 0) + 1);
  burst.timer = setTimeout(() => {
    bursts.delete(cwd);
    const total = [...burst.counts.values()].reduce((sum, count) => sum + count, 0);
    const detail = [...burst.counts].map(([command, count]) => `${command}×${count}`).join(" ");
    void trace(cwd, `${total} git forks: ${detail}`);
  }, QUIET_MS);
  bursts.set(cwd, burst);
}

export function isMissingProgram(error: unknown): boolean {
  return (error as { code?: string }).code === "ProgramNotFound";
}

/**
 * Runs `git` like `git` does, but kills it as soon as `enough(stdout so far)`
 * holds, so output that would be thrown away is never read. Resolves null
 * when it was killed.
 */
export async function gitWhile(
  cwd: string,
  args: readonly string[],
  enough: (stdout: string) => boolean,
): Promise<Output | null> {
  const started = Date.now();
  const child = await processes.spawn({
    command: "git",
    args: ["--literal-pathspecs", ...args],
    cwd,
    env: { GIT_OPTIONAL_LOCKS: "0", GIT_DIR: null, GIT_WORK_TREE: null, GIT_INDEX_FILE: null },
  });
  let stdout = "";
  let killed = false;
  child.onStdout(async (text) => {
    if (killed) return;
    stdout += text;
    if (enough(stdout)) {
      killed = true;
      await child.kill().catch(() => {});
    }
  });
  const [{ exitCode }] = await Promise.all([child.exited, child.stdoutEnded]);
  recordFork(cwd, args, started);
  return killed ? null : { exitCode, stdout, stderr: "" };
}

const quoted = (arg: string) => (/^[\w@%+=:,./-]+$/.test(arg) ? arg : `'${arg.replace(/'/g, `'\\''`)}'`);

/**
 * Runs `git` for a command the user started, adding it and its output to the
 * Version Control output. Rejects when Git cannot run in `repository`.
 */
export async function gitLogged(
  repository: string,
  args: readonly string[],
  stdin?: string,
  env?: Readonly<Record<string, string>>,
): Promise<Output> {
  const output = await git(repository, args, stdin, env);
  if (output === null) throw new Error("The repository is gone");
  await (await vcs.client())
    .log({
      backend: "git",
      repository,
      command: `git ${args.map(quoted).join(" ")}`,
      output: output.stdout + output.stderr,
      failed: output.exitCode !== 0,
    })
    .catch(() => {});
  return output;
}
