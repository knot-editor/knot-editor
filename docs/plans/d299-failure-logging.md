# D299 — Log what fails inside packages and native code

Status: 🚧 approved, not started. Roadmap item [D299](../roadmap.md).

## Goal

When a command, provider, callback, or native I/O operation fails at runtime,
the application log says what failed, in which package, and what it was
running. Only failures are logged, never routine calls, and none raises a
notice. A package that stops as a whole (heap limit, termination, panic) also
names the task it was running.

## Design

- **Target.** Knot's records about a package use `knot::extensions`;
  `knot::extension` stays the package's own `console` output, which already
  covers packages that want to log at debug, info, or warn.
- **Every line names the package and the task.** Display name and id, plus a
  label for what the turn was serving: a command name, a provider kind and
  its registration, a callback, or the entry module. The runtime receives the
  display name when it starts.
- **Uncaught exceptions and rejections are logged where the stack is known**,
  in the host, for every completion kind (commands, trees, provider calls,
  detached callbacks), at `error`, before the error is converted to an outcome.
- **Commands the user started** (keybinding, palette, menu) log a
  `HandlerFailure` at `error` on `knot::extensions`, and an `InvalidArgument`
  at `warn` on `knot::config`, since it is usually a bad binding. A command
  that throws therefore logs twice: the host line with the stack and the
  dispatcher line naming the command.
- **Native I/O** whose `Result` is dropped logs at `warn` on its subsystem's
  target (`knot::state`, `knot::files`, …).
- **No deduplication or rate limiting.** A provider that fails on every
  keystroke is rare enough to accept.

## Exclusions

- Failures returned to a package as API results, including the outcome of its
  own `executeCommand`.
- `InvalidTarget` and `Cancelled`: a target closing mid-command is normal.
- No notices, no log viewer changes, no new extension logging API.
- Channel sends and window updates whose result is dropped.

## Checkpoints

### 1. Task labels and display names in the host

Deliverables: each active execution and detached callback carries a label;
the runtime state carries the package's display name; `report_failure` and
the cancellation-listener failure print both.

Validation: host tests that a failing detached callback logs its label,
display name, and id.

Review gate: `just check`.

**Implementation context:** `ActiveCompletion` and the active-execution map in
`crates/knot-host/src/engine/capsule.rs` (`report_failure` at the top of the
turn methods); `cancellation_listener_failure_callback` in
`crates/knot-host/src/engine/marshal.rs`; runtime start in
`src/app/extensions/host.rs`, which owns `package_display_names`. Mirror the
`tracing::subscriber::with_default` capture in `src/app/logging.rs` tests.

**Model:** Opus, changes turn bookkeeping shared by every completion kind.

### 2. Log every uncaught exception and rejection

Deliverables: Command, Tree, and Call completions call `report_failure` with
their label for thrown exceptions and turn rejections, keeping the stack.

Validation: host tests that a throwing command, tree provider, and provider
call each log one `error` line with a stack.

Review gate: `just check`.

**Implementation context:** the exception and rejection branches of
`capsule.rs` that build `HandlerFailure`, `tree_failure`, and
`provider_call_response_from_v8` results.

**Model:** Sonnet.

### 3. Failed commands the user started

Deliverables: `dispatch` knows whether the user or a package started the
command; for the user, `HandlerFailure` and `InvalidArgument` outcomes are
logged with the command name and its owning package or native handler.

Validation: product tests: a failing user command logs; the same command run
through a package's `executeCommand` does not; `InvalidTarget` does not.

Review gate: `just check`.

**Implementation context:** `CommandDispatcher::dispatch` in
`src/app/commands/dispatch.rs` (every outcome passes through
`completion.complete`) and its callers: keymaps, palette, menus, and the
extension `executeCommand` handler. Asynchronous outcomes complete through
`CommandCompletion`, so log where it completes, not only in `dispatch`.

**Model:** Sonnet.

### 4. Name the task in whole-package failures

Deliverables: `Failure` carries the label of the turn that was running when
the package failed (heap limit, termination, panic), and the existing
"extension stopped" line prints it.

Validation: host test that a heap-limit failure during a command names the
command; product test of the logged line.

Review gate: `just check`.

**Implementation context:** `Failure` in `crates/knot-host/src/lifecycle.rs`,
the worker paths that build it, and `report_failure` in
`src/app/extensions/host.rs`.

**Model:** Opus, termination crosses the worker and foreground lifecycle.

### 5. Native I/O audit

Deliverables: dropped `Result`s on I/O log at `warn` with their subsystem
target. Known gaps: state database open, read, and debounced write
(`crates/knot-model/src/state_database.rs`), the walk and write in
`crates/knot-model/src/filesystem/local.rs`; then recovery, save, processes,
and the rest of the `let _ =` and `.ok()` sites on I/O. Docs: the
[application log](../decisions/platform.md#application-log) decision and
[development](../development.md#application-log) record the targets and what
is logged.

Validation: a test that a state database that cannot be written logs a
warning; focused tests for the other sites where a failure is easy to force.

Review gate: `just check`.

**Implementation context:** `grep -rn "let _ = \|\.ok()" --include='*.rs'`
over `src` and `crates`, skipping tests, channel sends, and window updates.

**Model:** Sonnet.
