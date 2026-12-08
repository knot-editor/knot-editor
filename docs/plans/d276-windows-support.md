# Windows support

Status: 🚧 in progress. Roadmap: D276 (test parity and CI) and
[D188](../roadmap.md) (good Windows citizen). Windows stays out of the launch
([launch plan](launch.md)); D189 (installer) is a separate item.

## Outcome

- `cargo nextest run --workspace --all-targets` passes on Windows with no test
  gated away that has a Windows meaning, and a nightly Windows job keeps it so.
- `knot.exe` opens from Explorer or the Start menu with no console window, and
  `knot` in a shell still prints `--help`, errors, and exit codes.

## Findings (2026-12-08, Windows 11, 2636 tests)

- Tests did not build: the `syntax_memory` example calls macOS's
  `malloc_zone_statistics`, and three tests use `std::os::unix` or
  `libc::kill`. Done: the example is macOS-only and those tests are
  `#[cfg(unix)]` with no Windows counterpart yet.
- 29 tests then fail at runtime, in four groups:
  - git fixtures: `vcs::remotes` (9) and `vcs::branches` (4) fail with
    `Please make sure you have the correct access rights`.
  - URI versus path: `workbench::explorer` (3) compare `/C:/…` to `C:\…`;
    `copy_requires_focused_selection_and_declines_on_terminal` is unexamined.
  - Vim `edit::*` (10) fail at an unexamined assertion.
  - `declared_api_options_are_accepted_by_the_real_host` fails on
    `process signal`: `knot-process` maps only `SIGKILL` and `SIGTERM` on
    Windows, both to a `taskkill /T /F`.
- `knot-process` already kills process trees on Windows (`taskkill /T /F`), so
  the process tests need no product work first.
- CI builds Windows only in `handler-platforms`, which runs a handful of crates.

## Design

- Each failing test is first diagnosed as a test assumption (fix the test, with
  a Windows-aware helper) or a product bug (fix the product, with a test that
  failed first). Tests are not gated to hide a bug; `#[cfg(unix)]` remains only
  for behavior with no Windows meaning, such as `chmod`.
- Windows test equivalents share helpers with their Unix siblings rather than
  forking the test.
- The nightly job runs the full suite on `windows-latest` as its own job in
  `nightly.yml`. It reports but does not gate the nightly release.
- D188: two executables. The editor is a GUI-subsystem `knot.exe`; a small
  console-subsystem launcher forwards arguments to a running Knot over the
  launch socket, or starts the editor detached and returns, printing `--help`
  and errors itself. This mirrors VS Code's `code.cmd`, and avoids reattaching a
  GUI process to its parent console, which breaks piping and redirects.

## Exclusions and deferred

- Installer, file associations, update path: D189.
- Windows per-platform polish beyond tests and the console (fonts, IME, title
  bar, DPI): found by use, tracked as bugs.
- Linux parity: the same tests will likely benefit, but D190 owns Linux.
- Enabling SIMD on Windows: D191.

## Checkpoints

### CP1 — The tests build ✅

Committed: gated the macOS example and the Unix-only tests.

### CP2 — Save-failure tests on Windows 🚧

**Model:** Sonnet.

Give `a_checkout_stops_when_a_file_cannot_be_saved` and
`a_commit_stops_when_a_file_cannot_be_saved` a Windows form: a chmod-free way
to make the save fail (such as a read-only target file or an exclusive handle),
shared by both tests.

**Implementation context:** `crates/knot-ext-vcs/tests/vcs/branches.rs`
(`a_checkout_stops_…`), `crates/knot-ext-vcs/tests/vcs/commit.rs`
(`a_commit_stops_…`); add the helper to the vcs test support module beside
`resolved_tempdir`. Read how the save path writes (`knot-model` document
providers) to pick a failure that really fails.

**Validation:** both tests pass on Windows and still pass on Unix.
**Review gate:** read the helper; run `cargo nextest run -p knot-ext-vcs -E
'test(cannot_be_saved)'`.

### CP3 — Process tests on Windows

**Model:** Sonnet.

Replace `libc::kill`/`killpg` and `sh` in the process tests with
cross-platform helpers (a `cmd`/PowerShell script that records its PID and
sleeps, a liveness check through a Windows process query), and make the
`process signal` assertion of `declared_api_options_are_accepted_by_the_real_host`
agree with `knot-process`'s Windows signal mapping, changing the product if
the mapping is wrong.

**Implementation context:** `src/app/product/tests/processes.rs`
(`is_alive`, `recorded_pid`, `wait_for_group_to_end`),
`src/app/product/tests/entitlements.rs` (`revoking_a_running_package…`),
`src/app/product/tests/startup.rs:694`, the `coverage` test package's
`exerciseFilesAndProcesses`, `crates/knot-process/src/lib.rs`
(`signal_number`, `kill_process_group`). Remove the `#[cfg(unix)]` gates added
in CP1.

**Validation:** the revoke test, `declared_api_options…`, and `knot-process`
tests pass on Windows and Unix.
**Review gate:** run the three tests on Windows.

### CP4 — Git fixtures on Windows

**Model:** Sonnet.

Diagnose and fix `vcs::remotes` and `vcs::branches` (13 tests): the remotes
the fixtures create are rejected by git on Windows.

**Implementation context:** `crates/knot-ext-vcs/tests/vcs/remotes.rs:27` and
`branches.rs:31` (the failing fixture calls), the fixtures' remote URL
construction and `git` invocation helpers in the same test module; check
whether the cause is a `file:` URL form, a `safe.directory` ownership check on
a temp directory, or a product bug in how the extension runs `git`.

**Validation:** `cargo nextest run -p knot-ext-vcs` passes on Windows.
**Review gate:** same command.

### CP5 — Path and URI mismatches

**Model:** Sonnet.

Fix the explorer URI-versus-path failures (3) and
`copy_requires_focused_selection_and_declines_on_terminal`, treating the
`/C:/` form as a possible product bug in URI to path conversion before
touching a test.

**Implementation context:** `crates/knot-ext-workbench/tests/workbench/explorer.rs`
(line 616 and the two siblings), `knot-model` resource URI normalization
(see [documents and persistence](../architecture/documents-and-persistence.md)),
`src/app/product/tests/editing.rs` (`copy_requires_…`).

**Validation:** the four tests pass on Windows and Unix, plus a `knot-model`
unit test for any converted path form.
**Review gate:** run those tests.

### CP6 — Vim `:edit` and `:write` on Windows

**Model:** Sonnet.

Diagnose the ten `knot-ext-vim` `edit::*` failures (probably path separators
in the file list or typed path) and fix the package or the tests.

**Implementation context:** `crates/knot-ext-vim/tests/vim/edit.rs:101`, the
Vim package's Ex file completion and path handling under
`crates/knot-ext-vim/packages/`.

**Validation:** `cargo nextest run -p knot-ext-vim` passes on Windows.
**Review gate:** same command.

### CP7 — Nightly Windows job

**Model:** Sonnet.

Add a `windows-tests` job to `nightly.yml` that builds and runs the full suite
on `windows-latest`, without gating the release, and update the platform
decision and development guide to say Windows is a tested platform.

**Implementation context:** `.github/workflows/nightly.yml` (mirror
`ci.yml`'s nextest step, its cache and `cargo-nextest` install; jobs there use
pinned action SHAs), `docs/decisions/platform.md`, `docs/development.md`.
Run `just check-ci-setup` (actionlint).

**Validation:** `workflow_dispatch` the job on the branch and see it pass.
**Review gate:** a green run URL; confirm a Windows failure does not block the
release jobs.

### CP8 — GUI-subsystem editor and console launcher

**Model:** Opus: a new executable with cold-start and single-instance races
(running instance versus detached start) and the Windows subsystem split.

`knot.exe` becomes GUI-subsystem. A new console-subsystem launcher prints
`--help` and argument errors, forwards a batch to a running Knot, or starts the
editor detached and returns, with exit codes matching the macOS launcher.

**Implementation context:** `crates/knot-app` (`main.rs`, `Cargo.toml`;
`#![windows_subsystem = "windows"]` on the editor, a second `[[bin]]` or new
`knot-cli` crate for the launcher), `src/app/launch_socket.rs` (named-pipe
forwarding already exists), `src/app/launcher.rs` (the macOS cold-start
analogue to mirror), the command-line parsing in `knot::run`. Where
`--help` and errors print must move to the launcher.

**Validation:** unit tests for argument parsing and for the
forward-or-start decision; an integration test of forwarding to a running
instance on Windows.
**Review gate:** from Explorer, `knot.exe` shows no console; in PowerShell and
`cmd`, `knot --help`, `knot file.txt`, and `knot nope` behave, and piping
`knot --help | more` works.

### CP9 — Shell command install and layout

**Model:** Sonnet.

Make **Shell Command: Install 'knot' command in PATH** put the launcher, not
the GUI executable, first on `PATH`, and settle the install layout (launcher in
a `bin` folder beside the editor, as VS Code does, since `PATH` finds `.exe`
before `.cmd`). Update the docs and close D188.

**Implementation context:** `src/app/shell_command.rs` and
`src/app/shell_command/windows.rs` (`folder_of`, `with_path_entry`), the
nightly archive's Windows layout, `docs/architecture/workbench-and-lifecycle.md`
launch paragraph, `docs/roadmap.md` (remove D188 and D276).

**Validation:** unit tests for the PATH entry and uninstall of the launcher
folder.
**Review gate:** run **Shell Command: Install 'knot' command in PATH**, open a
new terminal, run `knot --help`, then uninstall.
