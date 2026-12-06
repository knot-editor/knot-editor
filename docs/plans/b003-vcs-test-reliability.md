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

1. ✅ **Race and silent no-ops.** `update()` keeps the old baseline and
   staged text until the new answer replaces both; Stage/Unstage File fail
   when the backend is gone; `stageFile` and `unstageFile` throw outside the
   repository. Tests are JS package tests (`vcs/test/staging.test.ts`,
   `git/test/staging.test.ts`) using a held baseline answer. Not checked in
   the real app: that a thrown command error shows as a notice.

2. ✅ **Isolated shared git helper.** `crates/knot-ext-vcs/tests/vcs/repo.rs`
   sets the test git environment once per process (`GIT_CONFIG_GLOBAL=/dev/null`,
   no system config, fixed identity, `GIT_OPTIONAL_LOCKS=0`, and
   `GIT_CONFIG_COUNT` for `protocol.file.allow` and `commit.gpgsign`) and holds
   the helpers every vcs test file uses; they assert git's exit status. The
   suite passes under a hostile global config. Under plain `cargo test`
   (threads) the one-time `set_var` can race with other test threads; nextest
   runs one test per process.

3. ✅ **Waits and the clock.** `test_support::wait_until_eq` fails with the
   expected and last observed value, and the vcs tests use it for value
   comparisons. Nothing moved the fake clock in `git.rs`: the first baseline
   fetch, on a real git thread, finished after the edit and diffed the edited
   text, so the 150 ms debounce was never needed. The edit tests now
   `advance(DEBOUNCE)`; the re-run `vcs.stageFile` and the `diffhunks.rs`
   sleep loop are gone. A six-way parallel run under CPU load passed.

4. ✅ **Fake backend and test split.** The vcs tests run in three tiers,
   described in [version control](../architecture/version-control.md): the
   scriptable fake (`tests/vcs/fake.js`, `fake.rs`) for `@knot/vcs`
   behavior, real git without the watcher for `@knot/git` correctness, and
   `watch.rs` smoke tests for changes made outside Knot. Run time: 157 tests
   in 7.3 s (70 s summed) before, 160 in about 6 s after. Porting found that
   an open diff missed a change arriving while it opened; fixed in
   `filediff.ts`. The flapper still re-runs `vcs.stageFile` until the
   untracked file's repository resolves, which nothing visible shows
   (checkpoint 5).

5. ✅ **Investigate the flapper.** Not reproduced after checkpoints 1–4: 600
   runs of the test (16 parallel beside 8 `yes` processes) and 30 full-suite
   runs (6 parallel) passed. The CI failure predates them and its signature
   (`Completed` with no index change) matches the checkpoint 1 race and silent
   no-op, the likely cause. The remaining wait on `vcs.stageFile` for the
   untracked file retries only errors, the designed failure while its
   repository resolves.

6. 🚧 **Audit the other suites.**
   - Findings, ranked by risk (static read plus `scripts/ci-flakes.sh 30`):
     1. **Only CI flapper outside vcs:** `knot-model` `the_index_matches_the_disk_through_random_changes_and_reclassification`
        failed 5 of 26 reports, all on 2026-12-03; `10e12e85` (rescan on
        `.git/info` change) touched that area the same day. No failure since;
        not confirmed fixed.
     2. **Unisolated git:** `knot-ext-vim` `vim.rs:1003` and
        `src/app/product/tests/processes.rs:504` run `git` with the machine's
        global/system config, no `GIT_OPTIONAL_LOCKS=0`; the first sets
        identity per call, the second relies on the global one. The vcs
        `repo.rs` helper is not shared with them.
     3. **Unisolated shell:** `knot-terminal/tests/pty.rs:175`
        (`PtyOptions::default()`) starts the user's login shell and its rc
        files; the test depends on the user's `$SHELL`.
     4. **Real-time stand-ins:** fixed sleeps that wait for nothing observable:
        `document_watch.rs:97` (400 ms before every watcher settle, in a
        suite of tests), `terminal.rs:1114` and `:1905` (100 ms), `files.rs:231`
        (50 ms "give the worker time", a negative check),
        `session_tests.rs:384`, `pty.rs:189` (500 ms negative check),
        `knot-process` `lib.rs:487` (300 ms negative check). Negative checks
        cannot be made event-driven cheaply; the 400 ms one costs the most.
     5. **Blind waits:** `wait_until_eq` is used by 128 vcs call sites and
        none elsewhere; ~400 `wait_until` calls fail with "the condition never
        held". The hand-rolled deadline loops (`recovery.rs:671,729`,
        `terminal.rs:1118,1873,1955`, `engine_tests.rs:492,1237`,
        `storage.rs:650`) carry no observed value and re-run `settle` or sleep
        inside the loop.
     6. **Skipped silently:** `session_tests.rs:757,794` return early when
        `vim` or `less` is missing and still pass.
     7. **Unchecked exit status:** none found beyond item 2; the other
        `Command::new` uses assert success or are production code.
     8. **Tier:** the workbench/vim/languages suites are all end to end
        (gpui, V8, real packages), which is their purpose; no lower-tier
        candidate stood out. `wait_until`'s side-effect risk (a closure that
        dispatches) showed no case.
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

None.
