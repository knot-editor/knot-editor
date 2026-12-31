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

### 1. Empty targets and one `knot-app` binary 🚧

No empty test binary is built, `knot-app` links one integration binary, and the
startup test covers every bundled package.

**Implementation context**
- `test = false` on the lib of `crates/knot-ext-{languages,vcs,vim,workbench}`
  and `crates/knot-grammars`, and on the lib and bin of `crates/knot-app`.
- Move the three files of `crates/knot-app/tests/` to `tests/app/` as modules
  of a new `main.rs`. Fix the relative `include_str!` of `fake.js`.
- `bundled_packages_load_with_product_discovery`: take the names from the
  manifests of `packages()` instead of the list.

**Tests:** the same tests run as before; compare `cargo nextest list` counts.

**Review gate:** `just check`; `cargo nextest list --workspace` shows no
`knot-app` binary but `app`.

**Model:** Sonnet; mechanical.

### 2. Language cases report every topic

A failing topic no longer hides the ones after it.

**Implementation context**
- `src/test_support/cases.rs`: `Failures` gains a way to merge another one and
  to record a failure without a case, for the "must have cases" checks.
- `crates/knot-ext-languages/tests/languages/`: each topic's `check` returns
  `Failures`, including `highlights.rs` and `paste.rs`, which do not use it
  today. `main.rs` merges them, labelled by topic, and calls `assert_none`.

**Tests:** a unit test in `cases.rs` that merged failures are all reported.

**Review gate:** `just check`; break one case in a `brackets.jsonc` and one in a
`folds.jsonc`, and the test lists both.

**Model:** Sonnet; small and local.

### 3. One `knot-terminal` binary

**Implementation context**
- Move the six files of `crates/knot-terminal/tests/` to `tests/terminal/` as
  modules of a new `main.rs`.
- `environment.rs`: the test starts `current_exe()` with `--exact`, its own
  path, and a marker variable, passing the variables with `Command::envs`; the
  child runs the assertions. Mirror `linux_environment_contract` in
  `src/app/personal_config/tests.rs`, including its check that the child ran
  one test.

**Tests:** the existing ones. The Windows branch of `environment.rs` is only
checked by the `platforms` CI job.

**Review gate:** `just check`, then `cargo test -p knot-terminal`, which runs
all tests in one process.

**Model:** Sonnet; the pattern exists.

### 4. Isolated git environment and shared fixtures

No test calls `set_var`, and git helpers and the fake backend exist once.

**Implementation context**
- New `src/test_support/git.rs`: the variables of `isolate` and the helpers of
  `crates/knot-ext-vcs/tests/vcs/repo.rs`, with `Command::envs`.
  `cached_changes` stays in `knot-ext-vcs`.
- `src/app/product/driver/`: `start_with_config` (`product.rs`) and
  `launch_windows` (`application.rs`) install `ApplicationProcessEnvironment`
  with Knot's own environment plus those variables. Terminals do not read this
  global.
- Remove the copies in `vcs_integrations.rs` and `vim_integrations.rs`, and use
  the helper in `the_checked_example_runs_git_and_follows_lines`
  (`src/app/product/tests/processes.rs`), which must install the global itself.
- `knot-app`: `#[path = "../../../knot-ext-vcs/tests/vcs/fake.rs"] mod fake;`
  replaces `FakeRepository`.

**Tests:** a product test that a process an extension starts sees
`GIT_CONFIG_NOSYSTEM`.

**Review gate:** `just check`; `git grep set_var` finds only
`crates/knot-app/src/main.rs`.

**Model:** Opus; the environment crosses the driver, the host, and three crates.

### 5. Clock and sleeps

No test moves the clock inside a wait, and polling sleeps are gone.

**Implementation context**
- `search.rs` (6 loops) and `compare.rs` (2): `type_input` and `run` already
  settle, so try `advance(cx, delay)` followed by a plain wait. If the timer is
  not scheduled by then, fix the driver's `settle`, not the test.
- Replace the other `advance_clock` calls in tests under `src/app` with
  `advance`. `outlast_key_hold` in the driver uses it too. If a test cannot
  settle because it holds a package's turn, stop and ask.
- Replace hand-rolled polls with `wait_until` or `wait_until_eq`:
  `terminal/{mouse_tests,session_tests,view/tests}.rs`, `editor/tests.rs`, and
  `product/tests/{recovery,processes}.rs`.
- Keep the fixed sleeps that check that nothing happens: `session_tests.rs`
  (restart), `product/tests/{terminal,files}.rs`, `editor/tests.rs` (missing
  location), and `knot-terminal`'s `pty.rs`.
- `scripts/check-parks.sh`: also reject `advance_clock` outside the driver.

**Tests:** the changed tests pass 20 times in a row (`for i in {1..20}` around
`cargo nextest run` with a filter that selects them, stopping at a failure).

**Review gate:** `just check`, and the stress run.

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
