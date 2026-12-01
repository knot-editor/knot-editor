# Deterministic tests

Status: 🚧 planned. Goal: a test that passes locally passes on CI. Related:
[development](../development.md), [test speed](test-speed.md),
[B001](../roadmap.md#bugs),
[extension authoring and tests](../decisions/extension-host.md#extension-authoring-and-tests).

## Why

From 2026-11-26 to 2026-12-01, 16 of 34 CI runs failed, all in the Linux test
step, and from six causes:

| Class | Red runs | Example |
|---|---|---|
| Linux-only keys: `cmd-` is super on Linux | 8 | `workbench projects::bundled_projects_registry_…` |
| Fake clock moved by wall time | 6 | `vcs popup::a_new_baseline_…`, `vcs gutter::a_file_equal_…` |
| Asserting before the extension worker ran | 3 | `providers::…stale_call_aborts`, `changes::discard_…` |
| Reloading before the previous lifecycle stopped | 2 | `storage_tests`, `extension_buffer_tests` (`AlreadyAdmitted`) |
| Real product bug exposed by timing | 2 | tokio oneshot polled after close (`1446f934`) |
| Infra | 1 | macOS job cancelled |

Every flake was fixed one test at a time with one more wait. The driver makes
waiting opt-in, so a forgotten wait passes on a fast Mac and fails on a
4-vCPU runner.

## Rules

- **No real clock moves anything a test observes.** Product timers wait on
  gpui's fake clock, and only an explicit, fixed `advance` moves it. Wall time
  is allowed only as a hang guard and while blocking for an event from a real
  thread (V8 worker, file watcher, git, PTY); a test waits for the event,
  never for a duration, and never advances the fake clock inside a polling
  loop. Foreground product logic reads time from the executor clock, never
  `Instant::now()`.
- **Every driver action settles before returning**: the foreground parks and
  no package has a turn to run. Tests never call `run_until_parked`; Clippy
  forbids it outside the driver.
- **Platform-neutral keys.** The driver rejects `cmd-` and `super-`; tests
  press `secondary-`, which gpui maps to cmd on macOS and ctrl elsewhere.
- **No retries.** A flake is a bug in the test or the product; CI keeps
  failing on it, and the reports make it visible.

## Design

### gpui's test clock

`run_until_parked` runs ready tasks and never moves the clock. While parking
is forbidden (the default), gpui's `block_until` jumps the clock to the next
timer whenever the foreground is idle and the awaited future has not woken —
so a debounce fires or not depending on whether a real thread answered first.
With `allow_parking`, `block_until` parks the thread for real wakeups instead,
and the clock moves only through `advance_clock`. The driver turns parking on
for every product, and `test_support::advance(cx, duration)` advances the
clock by a fixed amount and then settles.

Draining timers while settling was rejected: recurring timers (caret blink,
notification frames) need an arbitrary horizon, and tests could no longer
observe the state before a timeout.

### Settling

`test_support::settle(cx)` is today's `park_packages`: run until parked and
the extension pool has no turn to run, falling back to a plain park when no
pool exists, so every gpui test can use it. Driver actions end with it instead
of `run_until_parked`. Window actions that wait for held keys keep the
window's `settle`. `wait_until` remains for real external events and blocks
on pool turns as now.

### Lifecycles

A test-support `unload` waits until the scheduler no longer holds the
lifecycle as running, so the next load of the same extension is admitted.

### Flake tracking

The nextest `ci` profile writes JUnit; CI uploads it as an artifact even when
tests fail. `scripts/ci-flakes.sh` fetches the reports of recent runs with
`gh` and counts failures per test.

## Exclusions

- A local Linux VM or container (disk cost).
- Retries in CI.
- Rewriting existing `wait_until` calls that settling makes redundant, unless a
  checkpoint touches the test anyway.
- The file watcher's own coalescing window, which runs on its thread at the OS
  boundary.

## Checkpoints

### 1. Flake reports in CI ✅

- `.config/nextest.toml`: `[profile.ci.junit] path = "junit.xml"`.
- `.github/workflows/ci.yml`: upload `target/nextest/ci/junit.xml` with
  `actions/upload-artifact` under `if: always()` (pinned by SHA like the other
  actions).
- `scripts/ci-flakes.sh [runs]`: lists recent CI runs on `main` and pull
  requests with `gh run list`, downloads their JUnit artifacts, and prints each
  failing test with its count and the runs it failed in.
- `docs/development.md`: the report and the script.

Validation: actionlint, run the script against a run with the artifact.

Review gate: the artifact appears on a CI run and the script prints its
failures. Pending: the artifact exists only after the first CI run of this
commit; the script was checked against a synthetic report.

**Implementation context:** the `ci` profile in `.config/nextest.toml`; the
`rust` job's Test step in `.github/workflows/ci.yml`; scripts style follows
`scripts/test-release-notes.sh`. The nextest JUnit lands under the target
directory, `target/nextest/ci/`.

### 2. Every action settles; no bare parks; neutral keys

- `test_support::settle` (public, from `driver/mod.rs`, replacing the
  `pub(super) park_packages`; keep `TestProduct::park_packages` delegating or
  replace its callers).
- Every driver method in `driver/{window,editor,editing,application,product}.rs`
  that ends or loops with `cx.run_until_parked()` settles instead.
- Replace the ~434 raw `run_until_parked` calls in `src/app/product/tests`, the
  ones in `crates/knot-ext-*/tests`, and those in other `src` unit tests with
  `settle`.
- `clippy.toml` at the workspace root: `disallowed-methods` for
  `gpui::TestAppContext::run_until_parked`,
  `gpui::VisualTestContext::run_until_parked`, and
  `gpui::BackgroundExecutor::run_until_parked`, with a reason that points to
  `settle`. The driver's calls carry the one `#[allow(clippy::disallowed_methods)]`
  each.
- `TestWindow::press` and the editor's key paths reject `cmd-` and `super-`
  with a message naming `secondary-`; the one remaining test that presses
  `cmd-` moves to `secondary-`.
- Run the workspace suite repeatedly with oversubscribed threads
  (`cargo nextest run --workspace --all-targets -j 40`, several times) and fix
  what fails.

Validation: `just check`; the repeated runs pass.

Review gate: review the driver diff and any test that needed more than the
mechanical replacement.

**Implementation context:** `wait_until`, `park_packages`, and `settle` live in
`src/app/product/driver/mod.rs`; `src/test_support/mod.rs` re-exports driver
items for the extension crates. `TestTree::gesture` (`driver/window.rs`)
already parks before and after, which is the model. `press` is at
`driver/window.rs` around `pub fn press`; editor key presses are in
`driver/editor.rs`. Some parks sit inside per-key loops (`press`,
`click_*_zone_button`); keep the loop and settle per step.

### 3. The fake clock moves only explicitly

- The product driver calls `cx.executor().allow_parking()` when it starts a
  product (`TestProduct::start*` in `driver/product.rs`, and the other
  product constructors in `driver/setup.rs`).
- `test_support::advance(cx, duration)`: `advance_clock` then `settle`.
- Remove `wait_past_debounce` (`crates/knot-ext-vcs/tests/vcs/main.rs`) and
  the local `wait_until` alias in `compare.rs`; tests advance past the gutter
  debounce explicitly, then assert.
- Audit the ~44 `advance_clock` call sites: none may sit inside a polling or
  `wait_until` loop (e.g. the indexed-roots test in `product/tests/files.rs`
  loops on wall time and advances on every turn). Each becomes a fixed
  `advance` at a fixed point, followed by a wait for the real event if one is
  involved.
- Foreground timing logic reads the executor clock: `src/app/recovery.rs`
  (`schedule`, the burst and due times) takes `now` from its executor instead
  of `Instant::now()`. Check the other non-test `Instant::now` reads found
  in `src/app` (`work_counts` is a diagnostic and stays).
- Fix the tests that relied on the implicit clock jump: they now fail on
  every run, so the full suite finds them.
- `docs/development.md`: a short Testing section with the rules above.

Validation: `just check`; repeated oversubscribed runs as in checkpoint 2.

Review gate: review the list of tests that needed an explicit `advance` and
the recovery change.

**Implementation context:** gpui's behaviour is in `gpui-pre-scheduler`
`TestScheduler::block_until` (the `!parking_allowed &&
advance_clock_to_next_timer()` branch) and `gpui-pre`
`BackgroundExecutor::{run_until_parked, advance_clock, allow_parking}`.
Extension `setTimeout` waits on `ExecutorTimers` in
`src/app/extensions/host.rs`, so it follows the fake clock. Timers that tests
already advance explicitly: `KEY_HOLD_TIMEOUT` (`driver/editor.rs`),
`SEQUENCE_TIMEOUT`, `VIEW_STATE_DEBOUNCE`, `PERSIST_DEBOUNCE`, notification
frames.

### 4. Awaited lifecycles

- A test-support `unload(host, key, cx)` that calls
  `ProductExtensionHost::unload` and waits until the pool no longer holds the
  lifecycle as running (add a test-only pool query if none exists).
- Replace the retry-on-`AlreadyAdmitted` loop in
  `src/app/extensions/host/storage_tests.rs` and use the helper in
  `extension_buffer_tests.rs` and the other test-module `unload` helpers.

Validation: `just check`; both tests pass 400 parallel runs
(`cargo nextest run --lib -E 'test(…)' --stress-count 400` or a loop).

Review gate: review the helper and its callers.

**Implementation context:** `ProductExtensionHost::unload` (`#[cfg(test)]`,
`src/app/extensions/host.rs`); admission in `knot-host`
`scheduler.rs` `StateMachine::admit` rejects while the previous lifecycle is
not `Stopping`/`Failed` or still `running`; the pool facade is
`crates/knot-host/src/pool.rs`.

### 5. Wrap up

- Re-check B001 under the stress recipe in its roadmap entry; close it if it
  no longer fails, otherwise leave it with what was learned.
- Move the rules and the clock rationale into `docs/development.md` and
  `docs/decisions/extension-host.md` (extension authoring and tests), then
  delete this plan.

Review gate: a week of CI runs from the flake report.
