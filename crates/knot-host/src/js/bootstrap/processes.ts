import { errorCode } from "./errors.js";
import { withFrame } from "./frames.js";
import { disposableHandle } from "./ownership.js";
import { request } from "./requests.js";
import { expectFunction, type Fn, type Opts, record } from "./values.js";

function processArguments(options: unknown) {
  const { command, args, cwd, env, windowsVerbatimArguments }: Opts =
    record(options, "process options must be an object");
  return { command, args, cwd, env, windowsVerbatimArguments };
}
export async function runProcess(options: Opts) {
  const result = await request("runProcess", { ...processArguments(options), stdin: options.stdin });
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
function processStream(process: number, stream: "stdout" | "stderr") {
  const listeners = new Set<Fn>();
  let running = false;
  let finish!: () => void;
  const ended = new Promise<void>((resolve) => { finish = resolve; });
  const pump = () => withFrame(null, async () => {
    while (listeners.size > 0) {
      let chunk;
      try {
        chunk = await request("readProcessOutput", { process, stream });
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
  const process = await request("spawnProcess", processArguments(options));
  const exited = withFrame(null, () => request("waitProcess", { process }))
    .then((status: Native) => Object.freeze({ exitCode: status.exitCode, signal: status.signal }));
  exited.catch(() => {});
  const stdout = processStream(process, "stdout");
  const stderr = processStream(process, "stderr");
  return Object.freeze({
    onStdout: stdout.listen,
    onStderr: stderr.listen,
    stdoutEnded: stdout.ended,
    stderrEnded: stderr.ended,
    write: (text: Native) => request("writeProcessInput", { process, text }),
    closeStdin: () => request("closeProcessInput", { process }),
    kill: (signal: Native) => request("killProcess", { process, signal }),
    [Symbol.asyncDispose]: () => request("disposeProcess", { process }),
    exited,
  });
}
