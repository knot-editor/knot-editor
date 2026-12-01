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
  no package has a turn to run. Tests never call `run_until_parked`; a
  lint script forbids it outside the driver.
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

The nextest `ci` profile writes JUnit, CI uploads it as the `junit` artifact
under `if: always()`, and `scripts/ci-flakes.sh [runs]` counts failures per
test (see [development](../development.md)). Verified on CI run 46696151977.

### 2. Every action settles; no bare parks; neutral keys ✅

Driver actions end with `test_support::settle`, tests never call
`run_until_parked` (`scripts/check-parks.sh`, run by `just lint` and CI;
Clippy can't enforce it because `#[gpui::test]` expands to the call), and the
driver rejects `cmd-`/`super-` keys in favor of `secondary-`. Tests that hold a
package's turn on purpose use `test_support::park`. Verified with `just check`
and five `-j 40` workspace runs.

### 3. The fake clock moves only explicitly ✅

Every product already allows parking (`allow_thread_wakeups`), so the clock
moves only through `test_support::advance(cx, duration)` (advance, then
settle). `wait_past_debounce` is gone: vcs tests advance past the 150 ms
debounce, then wait for the real event. The two `advance_clock` calls inside
polling loops (indexed roots in `files.rs`, the stale-call test in
`providers.rs`) are a fixed advance plus a wait. `src/app/recovery.rs` reads
`executor.now()`. The testing rules are in
[development](../development.md#ci). Verified with `just check` and three
`-j 40` workspace runs. `diffhunks.rs` still sleeps in a settle loop; it
waits on no product timer.

Review gate: the tests that needed an explicit `advance` (three vcs tests) and
the recovery change.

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
