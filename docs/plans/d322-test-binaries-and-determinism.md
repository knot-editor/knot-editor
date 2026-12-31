# Cut test link fan-out and fix test determinism

Status: 🚧 in progress. Roadmap item [D322](../roadmap.md).

## Goal

The suite links fewer binaries, never changes its own process environment, and
never moves the fake clock while polling. Nothing changes for the user.

## Design

- **Binaries.** Targets without unit tests set `test = false`. `knot-app` and
  `knot-terminal` each get one integration binary, laid out like
  `knot-ext-vcs/tests/vcs/main.rs`.
- **Language cases stay one test.** Startup, which compiles every query, is
  most of its 3.4 s, and nextest would repeat it in the process of each topic.
  Topics return their failures instead, and the test fails once with all of
  them. This replaces the split by topic the roadmap item suggests.
- **Environment.** Extension processes take theirs from the
  `ApplicationProcessEnvironment` global, so the test driver installs one with
  isolated git variables. `Command::envs` covers the git a test runs itself.
  A test of what a child inherits from Knot's own environment runs itself again
  as a child process with that environment.
- **Fixtures.** Git helpers live in `knot::test_support::git`. `knot-app`
  includes the fake backend of `knot-ext-vcs` with `#[path]`; a crate for one
  consumer was rejected.
- **Waiting.** A test waits for an event with `wait_until`, or moves the clock
  once with `advance`. A fixed sleep stays only where a test checks that
  nothing happens and no event can signal it, with a comment saying so.
- **Windows.** One helper replaces `add_window_view` without leaking the
  application, and a script check bans the original.

## Exclusions

- `test-support` gates, `cfg(test)` stand-ins, and merging
  `src/app/product/tests.rs` with the driver ([D323](../roadmap.md)).
- Moving windowed tests to headless or down to `node:test`, and platform CI
  coverage ([D324](../roadmap.md)).
- Bounded polls of operating system state in crates without gpui, such as
  `process_exists` in `knot-terminal` and `knot-process`.
- `set_var` in `crates/knot-app/src/main.rs`, which is production startup.

## Checkpoints

### 1. Empty targets and one `knot-app` binary ✅

Crates without unit tests build no empty test binary, `knot-app` links only
`app`, and the startup test takes the package names from their manifests.

### 2. Language cases report every topic ✅

Topics return their failures and the test reports them together. A malformed
case file or fixture still stops the test.

### 3. One `knot-terminal` binary ✅

The integration tests link one binary, `terminal`, and the environment test runs
itself again as a child process. Its Windows branch is still to be confirmed by
the `platforms` CI job.

### 4. Isolated git environment and shared fixtures ✅

`knot::test_support::git` holds the environment and the helpers, and the
driver's `install_globals` gives that environment to extension processes. It
also overrides the user's ignore and attributes files, which git reads without
a config file; the Node tests of `@knot/git` do the same. See
[development](../development.md).

### 5. Clock and sleeps

No test moves the clock inside a wait, and polling sleeps are gone.

**Implementation context**
- ✅ `search.rs` (6 loops) and `compare.rs` (2) call `advance(cx, delay)` once,
  then wait. `TestCommand::finish` in the driver settles, so a package has armed
  its timer for what a command changed.
- ✅ The other tests under `src/app`, and `outlast_key_hold` in the driver, use
  `advance`. The picker of `product/tests/key_hold.rs` waits for its rows on a
  held host request, so its package parks.
- ✅ Replace hand-rolled polls with `wait_until` or `wait_until_eq`:
  `terminal/{mouse_tests,session_tests,view/tests}.rs`, `editor/tests.rs`, and
  `product/tests/processes.rs`. In `product/tests/recovery.rs` everything runs
  on the test executor, so one settle replaces the poll.
- ✅ Terminal tests that advance past the quiet delay first wait for the session
  to have seen the output (`quiet_check_pending`), which a PTY thread signals.
  The shell then waits on `read`, so no later prompt puts the check off.
- ✅ Keep the fixed sleeps that check that nothing happens: `session_tests.rs`
  (restart), `product/tests/{terminal,files}.rs`, `editor/tests.rs` (missing
  location), and `knot-terminal`'s `pty.rs`.
- ✅ `scripts/check-parks.sh` also rejects `advance_clock` outside the driver.

**Tests:** the changed tests pass 20 times in a row (`for i in {1..20}` around
`cargo nextest run` with a filter that selects them, stopping at a failure).

**Review gate:** `just check`, and the stress run.

**Open:** the stress run sometimes fails in
`search::the_result_keys_step_through_the_matches_until_the_tab_closes`: the
second F4 leaves only the first opened match selected. The cause is unknown.

**Model:** Opus; a wrong wait is a flaky test.

### 6. A window helper that does not leak, for terminal tests

**Implementation context**
- A test helper beside the driver's `product_window` (`driver/setup.rs`), built
  on `add_window` and `VisualTestContext::from_window`, that returns the view
  and its context.
- Use it in `terminal/{mouse_tests,session_tests,view/tests}.rs` (37 calls),
  which leak PTYs.

**Tests:** one test that the application is released when the helper's context
is dropped.

**Review gate:** `just check`, then `cargo test -p knot --lib app::terminal`.

**Model:** Sonnet; one helper, then mechanical.

### 7. The remaining windows, and the ban

**Implementation context**
- Use the helper for the other `add_window_view` calls: `editor/tests.rs` and
  `editor/tests/`, `product/tests/`, `tooltip`, `text_input`, and `icons`.
- `scripts/check-parks.sh`: also reject `add_window_view`. Rename the script to
  match what it checks, in the `justfile`, `ci.yml`, and the docs.
- Docs: update the test sections of `docs/development.md`, record the single
  language test and the injected environment under
  [extension authoring and tests](../decisions/extension-host.md#extension-authoring-and-tests),
  then remove this plan and the roadmap item.

**Tests:** the existing ones.

**Review gate:** `just check`, then `cargo test -p knot --lib app::editor`.

**Model:** Sonnet; mechanical.
