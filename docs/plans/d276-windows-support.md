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

### CP2 — Save-failure tests on Windows ✅

The two save-failure tests share `block_saves` in `knot::test_support`, which
makes the file read-only on Windows (a read-only directory does not block
the atomic save there) and the directory read-only on Unix.

### CP3 — Process tests on Windows ✅

The process tests build their programs per platform (`sh` on Unix, PowerShell
on Windows), and the sleeper records its helper's pid so `taskkill /T` is
checked too. Windows has no signals: killing a process ends it with exit code 1
and no signal, which the tests and the `coverage` example accept. Verified on
Windows only.

### CP4 — Git fixtures on Windows ✅

The fixtures failed because `resolved_tempdir` returned a path with a
`\\?\` prefix, which Git reads as a network host; it now strips that prefix on
Windows. Verified on
Windows only.

### CP5 — Path and URI mismatches ✅

`ResourceUri::display_path` returned the raw URI path (`/C:/…`), so Copy Path
gave a wrong path on Windows; a file URI now yields the platform path. The
explorer tests compare against a separator-normalized path. Verified on
Windows only.

### CP6 — Vim `:edit` and `:write` on Windows ✅

The Vim package did not resolve Windows drive paths (`C:\…`, `C:/…`) typed in
`:e`, `:w` or `:saveas`, and listed file paths as `/C:/…`; `resolvePath` and
`pathOfUri` now handle them. The tests build file URIs with
`Url::from_file_path` and no longer canonicalize the fixture directory, which
adds the `\\?\` prefix. Verified on Windows only.

### CP7 — Nightly Windows job ✅

The nightly workflow runs the full suite on `windows-latest` in a `windows-tests`
job that nothing depends on, so it reports without gating the release; see
[development](../development.md#nightly-releases). Validated on CI through a
throwaway push-triggered copy of the job, not `nightly.yml` itself. Tests that
compared against the raw temp directory now use `resolved_tempdir`, since the
runner's temp path is an 8.3 short name.

### CP8 — GUI-subsystem editor and console launcher ✅

`knot.exe` is GUI-subsystem, and the `knot-cli` crate builds the console
launcher (`knot-cli.exe`, renamed and placed by CP9): it prints `--help` and
argument errors, relays `--version` from the editor, forwards paths over the
launch socket (now in `knot-model`), or starts the editor detached. Children
spawned by `knot-process` use `CREATE_NO_WINDOW`, since a GUI process has no
console to share. Its regression test is only meaningful when run from a
console. See [architecture](../architecture.md#system-map).

### CP9 — Windows nightly build 🚧

**Model:** Sonnet.

Add a `windows-build` job to `nightly.yml` that builds `knot.exe` and the
launcher on `windows-latest`, assembles the layout (launcher in a `bin` folder
beside the editor, as VS Code does, since `PATH` finds `.exe` before `.cmd`),
and uploads a zip to the nightly release. Like `windows-tests`, it reports
without gating the release, and Windows stays out of the launch.

**Implementation context:** `.github/workflows/nightly.yml` (the macOS build
jobs as a model), `docs/development.md#nightly-releases`.

**Validation:** the job runs on a throwaway push-triggered copy, and the zip
unpacks to the expected layout.
**Review gate:** download the zip from CI, unpack it, run `bin\knot.exe --help`
from a terminal and `knot.exe` from Explorer.

### CP10 — Shell command install

**Model:** Sonnet.

Make **Shell Command: Install 'knot' command in PATH** put the launcher, not
the GUI executable, first on `PATH`, following the CP9 layout. Update the docs
and close D188.

**Implementation context:** `src/app/shell_command.rs` and
`src/app/shell_command/windows.rs` (`folder_of`, `with_path_entry`),
`docs/architecture/workbench-and-lifecycle.md`
launch paragraph, `docs/roadmap.md` (remove D188 and D276).

**Validation:** unit tests for the PATH entry and uninstall of the launcher
folder.
**Review gate:** run **Shell Command: Install 'knot' command in PATH**, open a
new terminal, run `knot --help`, then uninstall.
