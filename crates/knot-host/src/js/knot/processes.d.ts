declare module "knot" {
  /** What a process is started with. */
  export interface ProcessOptions {
    /** The program to run. A name without a path separator is looked up on the
     * `PATH` of the environment the process gets. */
    readonly command: string;
    readonly args?: readonly string[];
    /** A file URI; the user's home directory by default. */
    readonly cwd?: string;
    /** Merged over the environment Knot inherited from the user's login shell;
     * `null` unsets a variable. */
    readonly env?: Readonly<Record<string, string | null>>;
    /** Pass `args` verbatim on Windows instead of quoting them for the C
     * runtime, for programs such as `cmd.exe` that do not parse `\"` escapes.
     * Defaults to `false`; ignored on Unix. */
    readonly windowsVerbatimArguments?: boolean;
  }
  export interface ProcessRunOptions extends ProcessOptions {
    /** Written to the process's standard input, which is then closed. */
    readonly stdin?: string;
  }
  export type ProcessSignal =
    "SIGHUP" | "SIGINT" | "SIGQUIT" | "SIGKILL" | "SIGTERM" | "SIGUSR1" | "SIGUSR2";
  /** How a process ended: `exitCode` is null when a signal ended it. */
  export interface ProcessExit {
    readonly exitCode: number | null;
    readonly signal: string | null;
  }
  export interface ProcessResult extends ProcessExit {
    readonly stdout: string;
    readonly stderr: string;
  }
  /** A running process started with `processes.spawn`. Once the process has
   * exited and both streams have been read to their ends, Knot releases the
   * handle and later calls reject with InvalidTarget. */
  export interface ProcessHandle {
    /** Calls `listener` with each chunk of standard output, in order. The
     * process reads ahead only as listeners finish, so a slow listener stalls
     * it on its pipe; output that arrives before the first listener attaches
     * is held until one does. Output is UTF-8 text, invalid bytes replaced.
     * Listeners attached to the same stream receive the same chunks. */
    onStdout(listener: (text: string) => void | Promise<void>): Disposable;
    onStderr(listener: (text: string) => void | Promise<void>): Disposable;
    /** Queues text for standard input.
     * @throws HostError with ProcessInputClosed after `closeStdin`. */
    write(text: string): Promise<void>;
    closeStdin(): Promise<void>;
    /** Signals the process's whole group, `SIGTERM` by default. */
    kill(signal?: ProcessSignal): Promise<void>;
    /** Releases the handle, killing the process group when it still runs.
     * Later calls with the handle reject with InvalidTarget. */
    [Symbol.asyncDispose](): Promise<void>;
    /** Resolves when the process exits. A process that writes more than its
     * pipe holds does not exit until its output is read. */
    readonly exited: Promise<ProcessExit>;
    /** Resolves once standard output has been read to its end and every
     * listener has finished with its last chunk. `exited` can resolve before
     * this, so await both before treating the output as complete. Output is
     * only read while a listener is attached, so this stays pending until
     * `onStdout` is called. */
    readonly stdoutEnded: Promise<void>;
    /** Like `stdoutEnded`, for standard error and `onStderr`. */
    readonly stderrEnded: Promise<void>;
  }
  /**
   * Runs programs on the user's computer, which a package declares with the
   * `process` entitlement in `knot.jsonc`. The user decides on the entitlement
   * before the package loads, so a package that declared it can always use
   * these. Each process starts in its own process group, and the group is
   * killed when the package unloads or restarts and when Knot quits. Cancelling a command does not kill its
   * processes: call `kill` from the command's `signal` abort listener.
   */
  export const processes: Readonly<{
    /** Runs the program to completion and collects its output.
     * @throws HostError with EntitlementNotDeclared, ProgramNotFound,
     * WorkingDirectoryNotFound, InvalidUri, or ProcessFailed. */
    run(options: ProcessRunOptions): Promise<ProcessResult>;
    /** Starts the program and returns a handle to stream its output and
     * control it. Rejects like `run`. */
    spawn(options: ProcessOptions): Promise<ProcessHandle>;
  }>;
}
