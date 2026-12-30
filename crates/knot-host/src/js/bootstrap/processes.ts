import { errorCode } from "./errors.js";
import { withFrame } from "./frames.js";
import { disposableHandle } from "./ownership.js";
import { request } from "./requests.js";
import { arrayItems, expectFunction, flag, type Fn, type Opts, record, string } from "./values.js";

const processSignals = new Set(["SIGHUP", "SIGINT", "SIGQUIT", "SIGKILL", "SIGTERM", "SIGUSR1", "SIGUSR2"]);
export function processArguments(options: Opts, allowStdin: unknown) {
  const value = record(options, "process options must be an object");
  const command = string(value.command, "process command must be text");
  const args = value.args === undefined
    ? []
    : arrayItems(value.args, (argument: unknown) => string(argument, "process arguments must be text"));
  const cwd = value.cwd === undefined ? null : string(value.cwd, "process cwd must be a file URI");
  const env = [];
  const unset = [];
  if (value.env !== undefined) {
    for (const [name, entry] of Object.entries(record(value.env, "process env must be an object"))) {
      if (name === "" || name.includes("=")) throw new TypeError("process env names must be nonempty and without =");
      if (entry === null) unset.push(name);
      else env.push(`${name}=${string(entry, "process env values must be text or null")}`);
    }
  }
  let stdin = null;
  if (allowStdin && value.stdin !== undefined) stdin = string(value.stdin, "process stdin must be text");
  const windowsVerbatimArguments = value.windowsVerbatimArguments === undefined
    ? false
    : flag(value.windowsVerbatimArguments, "process windowsVerbatimArguments must be a boolean");
  return [command, args, cwd, env, unset, stdin, windowsVerbatimArguments];
}
export async function runProcess(options: Opts) {
  const result = await request("runProcess", ...processArguments(options, true));
  return Object.freeze({
    exitCode: result.exitCode,
    signal: result.signal,
    stdout: result.stdout,
    stderr: result.stderr,
  });
}

// A stream reads its next chunk only after every listener finished with the
// previous one, so a slow listener stalls the child on its pipe. Output that
// arrives while no listener is attached waits in the application.
function processStream(id: unknown, stream: string) {
  const listeners = new Set<Fn>();
  let running = false;
  let finish!: () => void;
  const ended = new Promise<void>((resolve) => { finish = resolve; });
  const pump = () => withFrame(null, async () => {
    while (listeners.size > 0) {
      let chunk;
      try {
        chunk = await request("readProcessOutput", id, stream);
      } catch (error) {
        // The handle is gone: its process finished and drained, or its
        // lifecycle ended. Either way the stream is over.
        if (errorCode(error) === "InvalidTarget") { finish(); break; }
        throw error;
      }
      if (chunk === null) { finish(); break; }
      for (const listener of [...listeners]) {
        try { await listener(chunk); } catch (error) { void Promise.reject(error); }
      }
    }
    running = false;
  });
  const listen = (listener: unknown) => {
    expectFunction(listener, "process stream requires a listener");
    listeners.add(listener);
    if (!running) {
      running = true;
      pump();
    }
    return disposableHandle({ dispose: () => { listeners.delete(listener); return Promise.resolve(); } });
  };
  return { listen, ended };
}
export async function spawnProcess(options: Opts) {
  const id = await request("spawnProcess", ...processArguments(options, false));
  const exited = withFrame(null, () => request("waitProcess", id))
    .then((status: Native) => Object.freeze({ exitCode: status.exitCode, signal: status.signal }));
  exited.catch(() => {});
  const stdout = processStream(id, "stdout");
  const stderr = processStream(id, "stderr");
  return Object.freeze({
    onStdout: stdout.listen,
    onStderr: stderr.listen,
    stdoutEnded: stdout.ended,
    stderrEnded: stderr.ended,
    write: (text: unknown) => request("writeProcessInput", id, string(text, "process input must be text")),
    closeStdin: () => request("closeProcessInput", id),
    kill: (signal: unknown) => {
      if (signal !== undefined && !processSignals.has(signal as string)) throw new TypeError("unsupported process signal");
      return request("killProcess", id, signal ?? null);
    },
    [Symbol.asyncDispose]: () => request("disposeProcess", id),
    exited,
  });
}
