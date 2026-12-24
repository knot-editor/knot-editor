# Quoted task command lines on Windows (B006)

Status: 🚧 in progress. Source: B006 in the [roadmap](../roadmap.md).
Current behavior: [terminal](../architecture/terminal.md) and
[tasks](../extension-api/tasks.md).

## Outcome

A task's shell line, or a command line typed into Run Task, runs through
`cmd.exe` on Windows with its quoting and shell operators intact—including
inner quoted arguments (`git commit -m "a b"`) and lines whose first and last
tokens are both quoted (`"C:\Program Files\app.exe" "a b"`). Extensions opening
command terminals or spawning processes on Windows can opt into verbatim
argument passing for programs such as `cmd.exe` that do not parse C-runtime
`\"` escapes.

## Design

**Direct ConPTY on Windows.** `portable-pty` becomes a Unix-only dependency of
`knot-terminal`. On Windows, `knot-terminal` owns ConPTY directly over
`windows-sys` (`CreatePseudoConsole`, `ResizePseudoConsole`,
`ClosePseudoConsole`, `InitializeProcThreadAttributeList` and
`UpdateProcThreadAttribute` with `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`,
`CreateProcessW` with `EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT`,
anonymous pipes, `WaitForSingleObject`, `GetExitCodeProcess`, `GetProcessId`,
and `TerminateProcess`), because `portable-pty`'s `CommandBuilder` unconditionally
applies C-runtime `ArgvQuote` to every argument and offers no raw-argument API.

- The default shell stays `powershell`. Program names without a path separator
  resolve against `PATH` and `PATHEXT` of the child's effective environment;
  `working_directory` falls back to `USERPROFILE` when unset or missing.
- Environment merging on Windows matches variable names case-insensitively,
  preserving the latest key's casing, and strips `XDG_ACTIVATION_TOKEN`,
  `DESKTOP_STARTUP_ID`, `EDITOR`, and `VISUAL` as on Unix.
- The executable (`argv[0]`) is always `ArgvQuote`-quoted. When
  `Shell::verbatim_args` is `false` (the default), each argument is
  `ArgvQuote`-escaped and space-joined; when `true`, arguments are joined with
  single spaces verbatim (rejecting interior NULs), matching
  `std::os::windows::process::CommandExt::raw_arg`.
- `ClosePseudoConsole` flushes remaining console output onto the output pipe
  synchronously, so `Drop` must ensure the pipe cannot fill and block teardown
  once the reader stops.

**`windowsVerbatimArguments` in `terminals.open` and `processes`.**
`TerminalOptions` and `ProcessOptions` gain
`readonly windowsVerbatimArguments?: boolean` (default `false`, ignored on
Unix, rejected with `TypeError` when non-boolean or passed to `terminals.open`
without `command`). `knot_process::ProcessSpec` gains
`pub windows_verbatim_args: bool` and passes each argument through
`CommandExt::raw_arg` on Windows when `true`.

**`cmd.exe` invocation in `@knot/tasks`.** On Windows, a string task command or
ad-hoc Run Task line launches
`{ command: "cmd.exe", args: ["/d", "/s", "/c", `"${line}"`], windowsVerbatimArguments: true }`:
`/d` skips `cmd.exe` `AutoRun` registry commands, and `/s /c` strips the outer
quote pair around `"${line}"` and runs `line` untouched.

No decisions remain deferred.

## Exclusions

- Changing the default interactive terminal shell (`powershell`) or task shell
  (`cmd.exe` on Windows, `/bin/sh` on Unix), or adding a task-shell setting.
- Process-tree job objects on Windows PTYs beyond `TerminateProcess` and
  closing the pseudoconsole.

## Checkpoints

### 1. Windows ConPTY and verbatim arguments in `knot-terminal` 🚧

- ✅ `portable-pty` restricted to Unix; Windows PTY lifecycle implemented directly
  over `windows-sys` in `knot-terminal`.
- ✅ `Shell` carries `verbatim_args: bool`, honored by the Windows command-line
  builder and ignored on Unix.
- ✅ Cross-platform and Windows PTY integration tests cover quoted and verbatim
  command lines, I/O, resize, directory, environment, and teardown.

**Implementation context:** in `crates/knot-terminal/Cargo.toml`, move
`portable-pty` under `[target.'cfg(unix)'.dependencies]` and add
`[target.'cfg(windows)'.dependencies]` `windows-sys` (`Win32_Foundation`,
`Win32_Security`, `Win32_Storage_FileSystem`, `Win32_System_Console`,
`Win32_System_Pipes`, `Win32_System_Threading`). Split the platform primitives
out of `crates/knot-terminal/src/pty.rs` (`pty/unix.rs` over `portable-pty` and
`pty/windows.rs` over ConPTY) behind one internal child/master boundary while
keeping the reader, writer, and waiter thread loop in `pty.rs` shared. Add
`pub verbatim_args: bool` (default `false` in `Shell::new`, plus a builder or
constructor) on `knot_terminal::Shell`.

**Tests:** enable `crates/knot-terminal/tests/pty.rs` and `environment.rs` on
Windows (or add Windows cases alongside the Unix shell helpers) covering
`cmd.exe /d /s /c "\"...\""` with `verbatim_args: true` (inner quotes, quoted
program plus quoted argument, `&` chaining, exit code), standard `ArgvQuote`
with `verbatim_args: false`, input round-trip, resize, `working_directory`,
case-insensitive environment overrides and `EDITOR`/`VISUAL` stripping, and
`Drop` of a running command without hanging.

**Review gate:** `just check`, then in the running app on Windows open a
terminal (`New Terminal`), run commands, resize the pane, and close the tab.

**Model:** Opus — Win32 ConPTY FFI (`ProcThreadAttributeList`, handle/pipe
ownership, and deadlock-free `ClosePseudoConsole` teardown).

### 2. `windowsVerbatimArguments` in the extension API and `@knot/tasks`

- `windowsVerbatimArguments` supported on `processes.run`, `processes.spawn`,
  and `terminals.open`.
- `@knot/tasks` runs Windows shell lines with `cmd.exe /d /s /c "${line}"` and
  `windowsVerbatimArguments: true`.
- Architecture, decisions, and extension-API docs updated; B006 and this plan
  removed.

**Implementation context:** add `pub windows_verbatim_args: bool` to
`ProcessSpec` in `crates/knot-process/src/lib.rs`, using
`std::os::windows::process::CommandExt::raw_arg` per arg when set on Windows.
Add `readonly windowsVerbatimArguments?: boolean` to `TerminalOptions` and
`ProcessOptions` in `crates/knot-host/src/js/knot.d.ts`; validate and forward
it in `processArguments` and `openTerminal` in
`crates/knot-host/src/js/bootstrap.ts` (rejecting it without `command` in
`openTerminal`); decode it in `ProcessArguments`
(`src/app/extensions/host/handlers/process.rs`) and `TerminalArguments`
(`src/app/extensions/host/handlers.rs`, slot 12), threading it through
`CommandSpec` and `command_options` in `src/app/terminal/session.rs` into
`Shell::verbatim_args`. In `extensions/@knot/tasks/src/model.ts`, add
`windowsVerbatimArguments?: boolean` to `Launch` and update `shell(line, "windows")`
to return
`{ command: "cmd.exe", args: ["/d", "/s", "/c", `"${line}"`], windowsVerbatimArguments: true }`.
Update `docs/decisions/workbench-and-lifecycle.md` (Terminal section: direct
ConPTY on Windows instead of `portable-pty`, and why),
`docs/extension-api/application.md` (`terminals.open` shell-line note), remove
B006 from `docs/roadmap.md`, and delete this plan.

**Tests:** Windows test in `crates/knot-process/src/lib.rs` running
`cmd.exe /d /s /c` with quoted arguments and `windows_verbatim_args: true`;
argument-validation checks in `src/app/product/tests/operations.rs` and a
Windows command-terminal and `processes.run` test with quoted `cmd.exe`
arguments in `src/app/product/tests/processes.rs`; unit tests in
`extensions/@knot/tasks/test/model.test.ts` covering `launchOf` and
`adhocLaunch` on Windows with quoted lines.

**Review gate:** `just check`, then in the running app on Windows open
`Run Task` (`ctrl-alt-r`), run `git log -1 --format="%h %s"` and
`"cmd.exe" /c echo "a b"`, and click Rerun on the finished task tab.

**Model:** Sonnet.
