# B003 — VCS and Git test reliability

The `knot-ext-vcs` tests flap on CI. The latest:
`git::stage_file_stages_an_unsaved_edit_and_an_untracked_file` failed at
`git.rs:508`. `vcs.stageFile` returned `Completed`, yet the index never held the
edit. Setup took 0.37 s, then the wait ran its full 10 s, so this is a missed
event or a no-op command, not a slow machine.

An audit of the suite found problems in the product and in the tests:

- **Product race.** `update()` in `@knot/vcs` clears `follow.baseline` and
  `follow.staged` before awaiting the backend. Stage File and Unstage File
  read those fields at any time, so during a refetch Unstage reports "Nothing
  to unstage" falsely.
- **Silent no-ops.** Stage/Unstage File drop a backend that is gone and still
  complete. `@knot/git`'s `stageFile` writes nothing and still succeeds when
  the path is not below the repository.
- **Git is not isolated.** Neither the tests nor the extension's git ignore the
  machine's global and system config. Eleven copied `git` helpers differ in
  flags; most lack `GIT_OPTIONAL_LOCKS=0`, so their polling can take the index
  lock the extension needs. `cached_changes` ignores git's exit status.
- **Blind waits.** `wait_until` fails with "the condition never held" and no
  observed value. One wait re-runs `vcs.stageFile` until it completes;
  `diffhunks.rs` sleeps in a loop to "let anything finish".
- **Clock rule unclear.** Extension timers run on gpui's fake clock.
  `gutter.rs`, `popup.rs`, and `compare.rs` advance it past the 150 ms edit
  debounce; `git.rs` never does and still sees debounced marks, against the
  rule in [development](../development.md).
- **Everything is end to end.** Almost every test runs gpui, V8, real git,
  and the real file watcher, even when it checks only `@knot/vcs` behavior.

## Design

- **Race.** `update()` keeps the old baseline and staged text until the new
  answer arrives, then replaces both at once.
- **No silent no-ops.** A backend gone during Stage/Unstage File fails the
  command with an error notice. `stageFile` throws for a path outside the
  repository.
- **One test git helper.** A shared module in `tests/vcs/` replaces the eleven
  copies. Before the first git call it sets, once for the test process:
  `GIT_CONFIG_GLOBAL` to an empty file, `GIT_CONFIG_NOSYSTEM=1`, author and
  committer identity, and `GIT_OPTIONAL_LOCKS=0`. The extension's git
  inherits them, so the product code does not change. Every helper asserts
  git's exit status, readers included.
- **Waits that explain themselves.** `test_support::wait_until_eq(cx, probe,
  expected)` fails with the last observed value next to the expected one.
  The vcs tests use it wherever they compare values. Waits on a real event
  replace the re-run command and the sleep loop.
- **One clock rule.** Find what moves the fake clock past the debounce in
  `git.rs`, then make every vcs test follow the development rule:
  `advance(DEBOUNCE)` after an edit, `wait_until` only for real-thread events.
- **A scriptable fake backend.** The fixed backend of `gutter.rs` becomes a
  shared in-memory fake. Tests set its baseline, staged text, and status, and
  read back what stage, unstage, and discard received, through hidden
  `test.vcs.*` commands. Tests split three ways:
  - `@knot/vcs` behavior (gutter, popup, Stage/Unstage File, changes tree,
    commit panel) moves to the fake.
  - `@knot/git` correctness (index writes and filters, branches, stash,
    remotes, ref, status parsing) stays on real git, without the file
    watcher unless the test needs it.
  - Changes made outside Knot, seen through the watcher, keep a few smoke
    tests.

Excluded: changing how the product runs git for users; CI retries.

## Checkpoints

1. 🚧 **Race and silent no-ops.**
   - Deliverables: the `update()` fix; failing Stage/Unstage File when the
     backend is gone; `stageFile` throwing outside the repository.
   - Validation: tests that stage and unstage while a baseline refetch is in
     flight (a held backend answer on the fake of `gutter.rs`), and that a
     gone backend fails the command.
   - Implementation context: `extensions/@knot/vcs/src/extension.ts`
     (`update`, `stageCommand`, `drop`), `extensions/@knot/git/src/staging.ts`
     (`stageFile`). Mirror the held-request pattern of other product tests
     (`HeldReads` in `test_support`).
   - Review gate: `just check`; review the diff.
   - Scope note: `unstageFile` also throws outside the repository; the tests
     are JS package tests (`vcs/test/staging.test.ts`), not Rust.

2. **Isolated shared git helper.**
   - Deliverables: `tests/vcs/repo.rs` (name free) with the environment
     setup, `git`, `repository`, and readers such as `cached_changes`; all
     vcs test files use it.
   - Validation: the suite passes locally with a hostile global config
     (`core.autocrlf=true`, a `core.hooksPath` hook that fails).
   - Implementation context: the eleven `fn git` in
     `crates/knot-ext-vcs/tests/vcs/*.rs`; `main.rs` declares the module.
     Setting the environment is `unsafe` in edition 2024; do it once, before
     any thread starts git (nextest runs one test per process).
   - Review gate: `just check`.

3. **Waits and the clock.**
   - Deliverables: `wait_until_eq` in `src/test_support` and the driver;
     vcs tests use it; the clock question answered and every vcs test
     following one rule; the re-run `vcs.stageFile` and the `diffhunks.rs`
     sleep loop replaced.
   - Validation: the vcs suite; deliberately break one expectation to see
     the new failure message.
   - Implementation context: `src/app/product/driver/mod.rs` (`wait_until`,
     `advance`), `src/test_support/mod.rs` (re-exports),
     `src/app/extensions/host.rs` (`ExecutorTimers`), gpui's test
     dispatcher. Record the answer in [development](../development.md) if it
     changes the rule.
   - Review gate: `just check`; review the clock finding.

4. **Fake backend and test split.**
   - Deliverables: the shared scriptable fake backend package (test-only);
     `@knot/vcs` behavior tests moved to it; real-git tests reduced to
     `@knot/git` correctness and a few watcher smoke tests; a list of the
     tests removed or moved and why.
   - Validation: no behavior the old tests covered loses coverage; the
     suite's run time before and after.
   - Implementation context: the fixed backend in
     `crates/knot-ext-vcs/tests/vcs/gutter.rs`, the backend contract in
     `extensions/@knot/vcs/src/contract.ts`, `knot_bundled::BundledSource`
     for test packages.
   - Review gate: `just check`; review the moved and removed list.

5. **Investigate the flapper.**
   - Deliverables: the cause of the `stage_file_stages_an_unsaved_edit...`
     failure, from stress runs of the test (many parallel runs beside CPU
     load) with the new diagnostics, and its fix, or a confirmed finding that
     checkpoints 1–4 removed it.
   - Validation: the stress run passes after the fix.
   - Implementation context: the B001 stress method in the
     [roadmap](../roadmap.md#bugs); `scripts/ci-flakes.sh` for CI history.
   - Review gate: `just check`; review the cause.

6. **Audit the other suites.**
   - Deliverables: an audit of the non-vcs product tests (`knot`,
     `knot-ext-workbench`, `knot-ext-languages`, `knot-ext-vim`, terminal,
     processes) for the same patterns: unisolated external programs, blind or
     side-effecting waits, sleeps, real time standing in for the fake clock,
     unchecked exit statuses, end-to-end tests that a lower tier could
     cover. Findings ranked by risk.
   - Validation: none; findings only.
   - Implementation context: `scripts/check-parks.sh`, the testing rules in
     [development](../development.md), `scripts/ci-flakes.sh`.
   - Review gate: the user picks which findings become new checkpoints here
     and which become roadmap items.

## Deferred

- What makes the fake clock move in `git.rs` (checkpoint 3).
- The flapper's cause (checkpoint 5).
