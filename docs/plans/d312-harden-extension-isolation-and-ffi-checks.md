# Harden extension isolation, FFI checks, and Linux webview env setup

Status: 🚧 approved, not started. Roadmap item [D312](../roadmap.md). Updates
[`knot-app`](../../crates/knot-app/src/main.rs),
[`knot-webview`](../../crates/knot-webview/src/native.rs),
[`knot-host`](../../crates/knot-host/src/lib.rs), and a new
[`sanitize.yml`](../../.github/workflows/sanitize.yml) workflow alongside
[extension host](../architecture/extension-host.md),
[extension host decisions](../decisions/extension-host.md), and
[development.md](../development.md).

## Outcome

- On Linux, `WEBKIT_DISABLE_DMABUF_RENDERER=1` is set in single-threaded
  `knot-app::main()` before any background threads start, eliminating lazy
  multi-threaded `std::env::set_var` undefined behavior when opening the first
  web view.
- A panic inside `knot-host` while holding a pool, scheduler, timer, or
  per-capsule lock never poisons post-`catch_unwind` cleanup or neighbor
  extensions.
- V8 heap exhaustion or termination at the Rust/V8 boundary surfaces cleanly as
  an isolate `OutOfMemory` or `Terminated` lifecycle failure instead of
  panicking the worker, and an oversized string or payload in an active isolate
  rejects only that call instead of killing the package.
- A weekly and on-demand sanitizer workflow runs `knot-terminal` (linked
  against a Zig `ReleaseSafe` build of `libghostty-vt`) and `knot-host` tests
  under nightly Rust AddressSanitizer and debug UB precondition checks.

## Design

- **Single-threaded Linux webview environment (`knot-app`, `knot-webview`):**
  Move `if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()` +
  `unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") }` out of
  [`crates/knot-webview/src/native.rs`](../../crates/knot-webview/src/native.rs)
  (`linux::parent`) into the top of
  [`crates/knot-app/src/main.rs`](../../crates/knot-app/src/main.rs) under
  `#[cfg(target_os = "linux")]`, before `knot::run` spawns logging, gpui, or
  extension worker threads. Spawned terminals and child processes on Linux
  inherit the variable when unset, matching Tauri/wry applications.
- **Non-poisoning locks in `knot-host` (`parking_lot`):**
  Add `parking_lot = "0.12"` (already resolved at `0.12.5` in `Cargo.lock`) to
  `[workspace.dependencies]` in [`Cargo.toml`](../../Cargo.toml) and to
  [`crates/knot-host/Cargo.toml`](../../crates/knot-host/Cargo.toml). Replace
  `std::sync::{Mutex, Condvar}` across `knot-host` (`scheduler.rs`,
  `timers.rs`, and `engine/{mod,pool,capsule,modules,execution}.rs`) with
  `parking_lot::{Mutex, Condvar}`, dropping `PoisonError::into_inner` and
  `.lock().unwrap()`. Keep lock critical sections free of panicking operations
  so unpoisoned state remains consistent if a turn panics.
- **Two-tier V8 boundary allocation handling (`knot-host::engine`):**
  Remove `.unwrap()` and `.expect()` on fallible V8 calls
  (`v8::PromiseResolver::new`, `v8::String::new`, `v8::Function::new`,
  `v8::json::parse`, and object/array property writes) across
  [`marshal.rs`](../../crates/knot-host/src/engine/marshal.rs),
  [`capsule.rs`](../../crates/knot-host/src/engine/capsule.rs), and
  [`pool.rs`](../../crates/knot-host/src/engine/pool.rs):
  1. **Terminating or over heap limit (`status != ACTIVE` or
     `try_catch.has_terminated()`):** Return or propagate `status_error()` so
     `HEAP_LIMIT_EXCEEDED` preserves `RuntimeErrorKind::HeapLimitExceeded`
     (`FailureCause::OutOfMemory`) and `TERMINATED` preserves
     `RuntimeErrorKind::Terminated` rather than panicking while V8 unwinds or
     misreporting `Disposed`.
  2. **Active isolate (`status == ACTIVE`):** When a payload allocation fails
     (for example, an oversized host response or error detail string in
     `declared_response_to_v8`, `host_failure_exception`, or
     `boundary_exception`), reject only that request or turn with a static
     short fallback exception (`RangeError` / `KnotHostError`, falling back to
     `v8::String::empty(scope)`). Terminate and fail the isolate fatally only
     when `PromiseResolver::new` or the minimal static fallback allocation
     itself fails.
- **Periodic ASan + `ReleaseSafe` `libghostty-vt` workflow (`sanitize.yml`):**
  `rustc` has no `-Zsanitizer=undefined` (Rust checks `unsafe` standard-library
  preconditions when debug assertions are enabled), while the prebuilt
  `libghostty-vt` archives use Zig `ReleaseFast` (stripping Zig safety checks
  and C/C++ UBSan). Add
  [`.github/workflows/sanitize.yml`](../../.github/workflows/sanitize.yml),
  running weekly and on `workflow_dispatch` on `ubuntu-24.04` (modeled on
  [`audit.yml`](../../.github/workflows/audit.yml) and
  [`libghostty.yml`](../../.github/workflows/libghostty.yml)):
  - Read `VERSION` from
    [`crates/knot-terminal/build.rs`](../../crates/knot-terminal/build.rs),
    verify the signed `libghostty-vt` source and dependency tarballs with
    `minisign` against the pinned key from `libghostty.yml`, read
    `minimum_zig_version` from `build.zig.zon`, build `libghostty-vt` with Zig
    `-Doptimize=ReleaseSafe -Dcpu=baseline -Dtarget=x86_64-linux-gnu -Dvt-features=-kitty-graphics`,
    and localize non-`ghostty_*` symbols as `libghostty.yml` does.
  - Install Rust `nightly` (plus Node 24 for `knot-host`'s `build.rs`) and run
    `cargo +nightly test --locked --target x86_64-unknown-linux-gnu` with
    `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Zsanitizer=address -Cforce-frame-pointers=yes"`
    (target-scoped so host proc-macros and build scripts are not instrumented):
    - `-p knot-terminal` with `KNOT_LIBGHOSTTY_DIR` pointing at the
      `ReleaseSafe` prefix (running both Rust ASan/`ub_checks` and Zig
      safety/Clang UBSan inside `libghostty-vt`).
    - `-p knot-host` with
      `ASAN_OPTIONS="detect_leaks=0:allocator_may_return_null=1"` (V8 retains
      process-lifetime platform singletons and reserves large virtual cages).
- **Documentation:** Update [development.md](../development.md),
  [extension host](../architecture/extension-host.md), and
  [extension host decisions](../decisions/extension-host.md).

## Exclusions

- Coverage-guided fuzzing (`cargo-fuzz`) for `knot-terminal`, `knot-host`, and
  `knot-core`, split out to [D316](../roadmap.md).
- Stripping `WEBKIT_DISABLE_DMABUF_RENDERER` from child processes spawned on
  Linux.
- Running nightly sanitizers or Zig builds on pull requests in `ci.yml`.
- Replacing `std::sync::Mutex` in crates outside `knot-host`.

## Release notes

- Checkpoint 3 carries:
  `Release-note: Extensions that run out of memory during a host call now report an out-of-memory failure instead of an internal engine error.`
- Checkpoints 1, 2, and 4 carry no `Release-note:` trailer.

## Deferred decisions

- Fuzzing harness layout, corpus retention, and per-target CI budgets
  ([D316](../roadmap.md)).

## Checkpoints

### 1. Move Linux `WEBKIT_DISABLE_DMABUF_RENDERER` setup to `knot-app::main()`

Set `WEBKIT_DISABLE_DMABUF_RENDERER=1` (when unset) at the start of
`knot-app::main()` on Linux before `knot::run` spawns any threads, and remove
the lazy `std::env::set_var` from `knot-webview`.

- **Model:** Gemini Helium — small, self-contained startup and `cfg(target_os = "linux")` move.
- **Implementation context:**
  - Modify [`crates/knot-app/src/main.rs`](../../crates/knot-app/src/main.rs):
    before calling `knot::run(...)`, under `#[cfg(target_os = "linux")]`, check
    `std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()` and call
    `unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") }` with a
    `// SAFETY:` comment noting `main` has not spawned any threads yet.
  - Modify
    [`crates/knot-webview/src/native.rs`](../../crates/knot-webview/src/native.rs)
    (`linux::parent`, lines 66–79): remove the `WEBKIT_DISABLE_DMABUF_RENDERER`
    `set_var` block, keeping `gdk::set_allowed_backends("x11")` and
    `gtk::init()`, and note in a comment that the application binary sets
    `WEBKIT_DISABLE_DMABUF_RENDERER` at process start before threads exist.
- **Validation:** Run `just check`.
- **Review gate:** Inspect the `knot-app` and `knot-webview` diff (and, if on
  an X11/XWayland Linux machine, run **Markdown: Open Preview** to confirm the
  page still paints).

### 2. Switch `knot-host` locks to `parking_lot` and harden panic cleanup

Migrate `knot-host` from `std::sync::{Mutex, Condvar}` to
`parking_lot::{Mutex, Condvar}` so a panic under any pool, scheduler, timer, or
capsule lock cannot poison post-`catch_unwind` cleanup or neighbor lifecycles.

- **Model:** Gemini Helium — mechanical lock migration within one crate plus focused panic-isolation tests.
- **Implementation context:**
  - Modify [`Cargo.toml`](../../Cargo.toml) (`[workspace.dependencies]`): add
    `parking_lot = "0.12"` (matches `0.12.5` already in `Cargo.lock`, so
    `--locked` stays valid), and add `parking_lot = { workspace = true }` to
    [`crates/knot-host/Cargo.toml`](../../crates/knot-host/Cargo.toml).
  - Modify [`crates/knot-host/src/scheduler.rs`](../../crates/knot-host/src/scheduler.rs),
    [`crates/knot-host/src/timers.rs`](../../crates/knot-host/src/timers.rs),
    [`crates/knot-host/src/engine/mod.rs`](../../crates/knot-host/src/engine/mod.rs),
    [`crates/knot-host/src/engine/pool.rs`](../../crates/knot-host/src/engine/pool.rs),
    [`crates/knot-host/src/engine/capsule.rs`](../../crates/knot-host/src/engine/capsule.rs),
    [`crates/knot-host/src/engine/modules.rs`](../../crates/knot-host/src/engine/modules.rs),
    and [`crates/knot-host/src/engine/execution.rs`](../../crates/knot-host/src/engine/execution.rs):
    replace `std::sync::{Mutex, Condvar}` with `parking_lot::{Mutex, Condvar}`,
    updating `Condvar::wait(&mut guard)` and `Condvar::wait_while_for(&mut guard, ...)`
    call sites and removing `.unwrap()` / `PoisonError::into_inner` on lock
    acquisitions.
  - Check each lock critical section in `StateMachine`, `LifecycleFinalizer`,
    and `RuntimeLocalState` to ensure state updates remain consistent if an
    unwind happens.
  - Add unit tests in
    [`crates/knot-host/src/pool.rs`](../../crates/knot-host/src/pool.rs) or
    [`crates/knot-host/src/engine/tests.rs`](../../crates/knot-host/src/engine/tests.rs)
    exercising a panic while a capsule or scheduler-adjacent lock was held
    during a turn and verifying `execute_engine_turn` / `finalize` disposes the
    failed lifecycle cleanly while a neighbor extension keeps executing turns
    and timers.
- **Validation:** Run `just check`.
- **Review gate:** Inspect the `knot-host` lock changes and new panic-cleanup
  tests.

### 3. Make V8 boundary allocations fallible in `knot-host`

Replace panicking V8 boundary `.unwrap()` / `.expect()` calls with two-tier
fallible handling so heap-limit OOMs and terminations preserve their cause and
oversized payloads in an active isolate reject only the offending call.

- **Model:** Gemini Carbon — subtle V8 `TryCatch`, termination, and heap-limit unwinding behavior at the Rust/V8 boundary.
- **Implementation context:**
  - Modify [`crates/knot-host/src/engine/marshal.rs`](../../crates/knot-host/src/engine/marshal.rs):
    - `boundary_exception` (lines 27–44) and `host_failure_exception` (lines
      1705–1725): mirror `coded_error` in
      [`modules.rs`](../../crates/knot-host/src/engine/modules.rs) (lines
      651–668). When `v8::String::new` on a dynamic error message or `details`
      JSON returns `None`, fall back to a short static string (or
      `v8::String::empty(scope)`) and omit unallocatable `details`; avoid
      unwrapping `try_from`, `v8::String::new`, `v8::json::parse`, or
      `set_property`.
    - `host_request_callback` (line 58): handle `v8::PromiseResolver::new(scope)`
      returning `None` by calling `scope.terminate_execution()` (if not already
      terminating) and returning without panicking so the turn exits through
      `execution_error` / `settle_turn`.
    - `declared_response_to_v8` (lines 1727–1756): replace `.expect(...)` on
      `serde_json::to_string` and `v8::String::new(scope, &json)` with a
      `BoundaryError::Range` / `TransportError` exception via
      `boundary_exception`, rejecting only that request when the isolate is
      still `ACTIVE` while letting `settle_turn` finalize the isolate if
      `status != ACTIVE`.
  - Modify [`crates/knot-host/src/engine/capsule.rs`](../../crates/knot-host/src/engine/capsule.rs)
    and [`crates/knot-host/src/engine/pool.rs`](../../crates/knot-host/src/engine/pool.rs):
    - Extract a small helper on `RuntimeCapsule` for wrapping non-`Promise`
      return values at the four `v8::PromiseResolver::new(try_catch).expect(...)`
      sites (`start_notification_turn`, `start_command_turn`,
      `start_provider_turn`, `run_root_turn`): on `None` or failed `resolve`,
      return `self.status_error()` when `try_catch.has_terminated()` or
      `self.status != ACTIVE`, else call `try_catch.terminate_execution()` and
      return a fatal `RuntimeErrorKind::Engine` error, routing through each
      turn's existing error branch.
    - Check `settle_host_response` (lines 1150–1174): if `resolver.resolve` or
      `resolver.reject` returns `None` while `status == ACTIVE`, call
      `scope.terminate_execution()` so `settle_turn` fails the lifecycle
      cleanly.
    - In `initialize_extension_context` (`engine/pool.rs`, lines 894–1002) and
      script/module entry helpers, map `None` from V8 allocations through
      `state.status` (`HeapLimitExceeded` / `Terminated`) rather than hardcoded
      `RuntimeError::disposed()`.
  - Add unit tests in
    [`crates/knot-host/src/engine/tests.rs`](../../crates/knot-host/src/engine/tests.rs):
    - An isolate with a tight `ExtensionConfig::with_heap_limit(...)` exhausting
      its heap right at a host call / response / non-promise return reports
      `RuntimeErrorKind::HeapLimitExceeded` (`FailureCause::OutOfMemory`) and
      does not affect a neighbor isolate.
    - A host response whose serialized JSON exceeds V8's string limit (or a
      boundary string allocation failure in an `ACTIVE` isolate) rejects that
      request with an error and leaves the isolate alive for subsequent turns.
- **Validation:** Run `just check`.
- **Review gate:** Inspect the `marshal.rs` / `capsule.rs` / `pool.rs` diff and
  test cases; optionally smoke-check **Developer: Show Extension Memory** and
  **Developer: Restart Extension…** in `just run`.

### 4. Add periodic ASan + `ReleaseSafe` `libghostty-vt` workflow and update docs

Add the weekly and on-demand `.github/workflows/sanitize.yml` workflow, update
architecture, decisions, and development documentation, and retire this plan
and D312 from the roadmap.

- **Model:** Gemini Helium — workflow setup mirroring `audit.yml` and `libghostty.yml`, plus documentation updates.
- **Implementation context:**
  - Create [`.github/workflows/sanitize.yml`](../../.github/workflows/sanitize.yml):
    - Mirror [`audit.yml`](../../.github/workflows/audit.yml) for permissions
      (`contents: read`), concurrency (`sanitize-${{ github.ref }}`), triggers
      (weekly `schedule` + `workflow_dispatch`), and pinned `actions/checkout`
      and `Swatinem/rust-cache` SHAs.
    - Mirror [`libghostty.yml`](../../.github/workflows/libghostty.yml) for
      downloading and `minisign`-verifying `libghostty-vt-$VERSION.tar.gz` and
      `libghostty-vt-$VERSION-deps.tar.gz` (extracting `VERSION` from
      [`crates/knot-terminal/build.rs`](../../crates/knot-terminal/build.rs) and
      `minimum_zig_version` from `build.zig.zon`), installing Zig via pinned
      `mlugg/setup-zig`, building with `-Doptimize=ReleaseSafe -Dcpu=baseline -Dtarget=x86_64-linux-gnu -Dvt-features=-kitty-graphics`,
      and running `ld -r --whole-archive` + `objcopy --wildcard --keep-global-symbol='ghostty_*' --remove-section=.group`
      into `$RUNNER_TEMP/libghostty`.
    - Install Node 24 (`actions/setup-node` pinned SHA from `ci.yml`) and a
      minimal Rust `nightly` toolchain (`rustup toolchain install nightly --profile minimal`),
      then run:
      - `KNOT_LIBGHOSTTY_DIR="$RUNNER_TEMP/libghostty" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Zsanitizer=address -Cforce-frame-pointers=yes" cargo +nightly test --locked --target x86_64-unknown-linux-gnu -p knot-terminal`
      - `ASAN_OPTIONS="detect_leaks=0:allocator_may_return_null=1" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Zsanitizer=address -Cforce-frame-pointers=yes" cargo +nightly test --locked --target x86_64-unknown-linux-gnu -p knot-host`
  - Modify [`docs/development.md`](../development.md): document the weekly and
    manual `sanitize.yml` workflow alongside `audit.yml`, and note under
    `## libghostty-vt` that `sanitize.yml` reads `VERSION` from
    `crates/knot-terminal/build.rs`.
  - Modify [`docs/architecture/extension-host.md`](../architecture/extension-host.md):
    state that host locks are non-poisoning and that boundary V8 allocation
    failures preserve `OutOfMemory` / `Terminated` causes when terminating while
    rejecting oversized single payloads in an active isolate.
  - Modify [`docs/decisions/extension-host.md`](../decisions/extension-host.md)
    (`## Extension runtime`): briefly record why boundary allocation failures
    distinguish heap-limit termination from single-call allocation refusal
    rather than killing a healthy package on an oversized string.
  - Remove `docs/plans/d312-harden-extension-isolation-and-ffi-checks.md` and
    remove D312 from [`docs/roadmap.md`](../roadmap.md) (both `Next up` and
    `Architecture and technical debt`).
- **Validation:** Run `just check` (includes `actionlint` via
  `just check-ci-setup`).
- **Review gate:** Review the `sanitize.yml` and documentation diffs, then
  dispatch `sanitize.yml` once via `workflow_dispatch` on GitHub Actions to
  confirm both sanitizer runs pass on `ubuntu-24.04`.
