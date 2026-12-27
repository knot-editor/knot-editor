// The task model: what a context is, which tasks apply to it, and the terminal
// a task runs in. Pure data and functions, so tests need no host.

/** The container tool window tasks run in. */
export const TASKS_VIEW = "builtin.tasks";

export type Platform = "macos" | "windows" | "linux";
export type Context = {
  readonly uri: string | null;
  readonly line: number | null;
  readonly root: string | null;
  readonly window: string;
};
export type Command = string | { readonly program: string; readonly args?: readonly string[] };
export type Env = Readonly<Record<string, string | null>>;
/** A value, or a function of the context returning it. */
export type Resolvable<T> = T | ((context: Context) => T | Promise<T>);

export type Task = {
  readonly label: string;
  readonly command: Resolvable<Command>;
  readonly cwd?: Resolvable<string>;
  readonly env?: Resolvable<Env>;
  readonly folder?: string;
  readonly location?: "editor";
};

/** A defined task and its identity, which names its terminal. */
export type Entry = { readonly id: string; readonly task: Task };

/** What `terminals.open` takes to run a task. */
export type Launch = {
  command: string;
  args: string[];
  windowsVerbatimArguments?: boolean;
  cwd?: string;
  env?: Env;
  name: string;
  key: string;
  location: string;
};

const resolve = async <T>(value: Resolvable<T>, context: Context): Promise<T> =>
  typeof value === "function" ? (value as (context: Context) => T | Promise<T>)(context) : value;

const trimmed = (uri: string) => uri.replace(/\/+$/, "");

/** Whether `uri` is `folder` or below it. */
export function isUnder(uri: string, folder: string): boolean {
  const base = trimmed(folder);
  return uri === base || uri.startsWith(`${base}/`);
}

/** Whether a task shows in a context: unrestricted, or the context is under its folder. */
export function appliesTo(task: Task, context: Context): boolean {
  if (task.folder === undefined) return true;
  const where = context.uri ?? context.root;
  return where !== null && isUnder(where, task.folder);
}

/** The root of `roots` holding `uri`, the deepest one; else the first root. */
export function rootFor(uri: string | null, roots: readonly string[]): string | null {
  const holding = uri === null ? [] : roots.filter((root) => isUnder(uri, root));
  holding.sort((a, b) => trimmed(b).length - trimmed(a).length);
  return holding[0] ?? roots[0] ?? null;
}

/** The shell that runs a line on `os`. `/d` skips AutoRun, and `/s /c` strips
 * the outer quotes around the whole line so `cmd.exe` runs `line` verbatim. */
function shell(line: string, os: Platform): { command: string; args: string[]; windowsVerbatimArguments?: boolean } {
  return os === "windows"
    ? { command: "cmd.exe", args: ["/d", "/s", "/c", `"${line}"`], windowsVerbatimArguments: true }
    : { command: "/bin/sh", args: ["-c", line] };
}

/** The terminal launch of a task in a context. */
export async function launchOf(entry: Entry, context: Context, os: Platform): Promise<Launch> {
  const { task } = entry;
  const command = await resolve(task.command, context);
  const cwd = task.cwd === undefined ? (context.root ?? undefined) : await resolve(task.cwd, context);
  const env = task.env === undefined ? undefined : await resolve(task.env, context);
  const launch: Launch = {
    ...(typeof command === "string"
      ? shell(command, os)
      : { command: command.program, args: [...(command.args ?? [])] }),
    name: task.label,
    key: `task:${entry.id}`,
    location: task.location ?? TASKS_VIEW,
  };
  if (cwd !== undefined) launch.cwd = cwd;
  if (env !== undefined) launch.env = env;
  return launch;
}

/** The tasks that apply to a context, in definition order. */
export function visible(entries: readonly Entry[], context: Context): Entry[] {
  return entries.filter((entry) => appliesTo(entry.task, context));
}

/** The name of a root's ad-hoc history; roots keep separate lists. */
export const historyName = (root: string | null): string => `tasks.adhoc:${root ?? ""}`;

const ADHOC = "adhoc:";

/** The picker ID of a recent ad-hoc line. */
export const adhocId = (line: string): string => `${ADHOC}${line}`;

/** The line a picker ID names, or null for a task's ID. */
export function adhocLine(id: string): string | null {
  return id.startsWith(ADHOC) ? id.slice(ADHOC.length) : null;
}

/** The terminal launch of an ad-hoc line, run at the root; the line names its terminal. */
export function adhocLaunch(line: string, root: string | null, os: Platform): Launch {
  const launch: Launch = {
    ...shell(line, os),
    name: line,
    key: `${ADHOC}${root ?? ""}:${line}`,
    location: TASKS_VIEW,
  };
  if (root !== null) launch.cwd = root;
  return launch;
}

/** The picker rows of recent ad-hoc lines, in the order given. */
export function adhocItems(lines: readonly string[]): { id: string; label: string; description: string }[] {
  return lines.map((line) => ({ id: adhocId(line), label: line, description: "Recent command" }));
}
