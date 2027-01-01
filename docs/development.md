# Development and CI

The repository pins the Rust version in
[rust-toolchain.toml](../rust-toolchain.toml). Rustup selects this version for
local commands and CI, installing it when it is not already available. The
minimal profile includes the compiler and Cargo; Clippy and rustfmt are added
explicitly.

Run `just check` for local formatting, Clippy, Rust and extension tests, and
[actionlint](https://github.com/rhysd/actionlint) on the workflows (`brew install
actionlint`). Run `just app` to build
the macOS app bundle locally.

On Linux, building needs the system libraries CI installs, among them
`libwebkit2gtk-4.1-dev` for web views (Arch: `webkit2gtk-4.1`).

`just run` (`cargo run -p knot-app`) behaves like the `knot` command: while
any Knot runs, whatever its build, it forwards its paths there and exits, so
quit that Knot to run your build.

Rust tests run under [cargo-nextest](https://nexte.st), which runs each test
in its own process and in parallel across test binaries: install it with
`cargo install --locked cargo-nextest` and run `cargo nextest run
--workspace --tests`. The project writes no doc tests: nextest does not run
them and their harness is slow. [`.config/nextest.toml`](../.config/nextest.toml) holds the
`ci` profile, which reports every failure instead of stopping at the first and
writes a JUnit report. CI uploads it as the `junit` artifact even when tests
fail, and `scripts/ci-flakes.sh [runs]` downloads the reports of the recent CI
runs (default 30) with `gh` and prints each failing test with its count and the
runs it failed in.
`cargo bench -p knot-core -p knot-model` runs the Criterion benchmarks
in release mode (a few minutes); `cargo bench -p knot-core -p knot-model -- --save-baseline <name>` and
`--baseline <name>` compare before and after a change. CI does not gate them. [Benchmarks](reports/benchmarks.md)
holds the recorded baseline.
`cargo run --release -p knot-model --example perf_fixtures -- <dir>` writes large generated files; a release launch with `KNOT_PERF_QUIT=1` in a
throwaway `HOME` times it to its first frame (keep its window uncovered: macOS
paints no frames in a covered one, so it never quits); `scripts/perf-latency.swift <app>` times
keystroke to frame in any running editor's window, `-v` printing each press
(compile the Swift scripts with `swiftc -O`; they need Screen Recording, Accessibility, and System Events automation for
the terminal); `scripts/perf-open.swift <app> [file]` times any editor's launch to its
window and to settled content and reads its memory (`-f <dir>` saves the
frames); `scripts/perf-profile.py` reads a samply profile of such a run.
`KNOT_LOG=knot::perf=debug` traces each key through Knot's frames: `key` (the
keystroke intercept and `insertText:`), `render`, `paint` (with the
`view`'s entity ID and the buffer `revision`, selection, and `syntax`
generation it painted), and `frame end`.
Every event's `mach_ms` is the mach uptime in milliseconds, the clock
`perf-latency -v` prints as `post` and `frame` for each press, so a press's
events are those from its `post` to its `frame`, and the press is visible
from the first `paint` of the new revision.
Work whose amount tests bound (window draws, host requests, whole-text reads,
syntax queries) is `trace` events under the same target. Tests count them with
`knot_model::perf::testing::TraceCounts`; check in the same test that the count
sees the event, since one that is never emitted also reads zero.
[Performance](reports/performance.md) holds the comparison with other editors.
`scripts/test-timings.py` runs the suite under the `timings` profile and prints the
slowest tests and the totals per binary and module; compare runs on one
machine, since parallel runs include contention.
[Test speed](reports/test-speed.md) records what was measured and why. Write
randomized tests as `proptest` properties, not hand-rolled seeded generators,
so failures shrink.

Each extra test binary is a link of its own, so a crate's integration tests
build one, `tests/<name>/main.rs`, and a target without unit tests sets
`test = false` and `bench = false`. The suite does not run with
`--all-targets`, which ignores both settings and also links every example.

Cargo never deletes old build output, so `just test`, and with it `just check`,
ends by running `scripts/sweep-target.mjs`, which deletes stale debug artifacts
and keeps the debug build under about 20 GB. `just sweep` runs it alone,
`just sweep-release` does the same for release builds, which nothing sweeps
automatically, and `node scripts/sweep-target.mjs --help` lists its limits and `--dry-run`.

Sibling git worktrees can share compiled dependencies, while each keeps its own
`target/` for final binaries and reports, with a `.cargo/config.toml` in their
parent folder, outside the repository:

```toml
[build]
build-dir = "target" # relative to the folder that contains .cargo
```

The [CI workflow](../.github/workflows/ci.yml) runs on pull requests and pushes
to `main`:

- The Rust job uses Ubuntu 24.04. It checks that formatting produces no diff,
  runs Clippy with warnings as errors (inheriting the shared
  `[workspace.lints]` policy in `Cargo.toml`), and tests all Rust targets under
  nextest. Clippy and tests use the committed `Cargo.lock`
  through `--locked`.
- The check-ci-setup job runs actionlint on every workflow file and tests the
  nightly cask rendering, release notes, and target sweeping scripts.
- The platforms job runs on macOS and Windows. It tests handler
  declarations, linked inventory discovery, the `knot-terminal` crate,
  `knot-webview`, `knot-cli`, `knot-model` (`watch`, `launch_socket`,
  `filesystem`), and the `knot` library (`shell_command`, `launcher`), then
  builds the product binary. It does not run the full suite on those
  platforms; the macOS and Windows nightly workflows run it on their
  respective platforms.

The [dependencies workflow](../.github/workflows/dependencies.yml) runs `cargo
deny --locked --workspace check bans licenses sources` against
[`deny.toml`](../deny.toml) (licenses, sources, and new duplicate crate versions
across all target platforms) on pull requests and pushes to `main` that change
`Cargo.lock`, a `Cargo.toml`, `deny.toml`, or the workflow file.

The [audit workflow](../.github/workflows/audit.yml) checks for security
advisories and yanked crates with `cargo deny --locked --workspace check
advisories` and `npm --prefix scripts/extensions audit`. It runs only weekly and
on demand, so a newly published advisory never fails a push or a pull request.

The [sanitize workflow](../.github/workflows/sanitize.yml) runs weekly, on
demand, and when its workflow file changes, on Ubuntu 24.04. It builds
`libghostty-vt` from its signed release tarballs with Zig `ReleaseSafe`
(keeping Zig safety checks and Clang UBSan) and tests `knot-terminal` and
`knot-host` under nightly Rust with AddressSanitizer and debug `unsafe`
precondition checks.

Every job selects its Rust toolchain before restoring its cache. The
Rust jobs cache downloaded crates and compiled dependencies; the audit job
installs a prebuilt `cargo-deny` binary. Pull requests restore
caches, while pushes and scheduled runs can save them. A newer run for the same
branch cancels an older run.

These workflows have read-only repository permissions and pin external actions
to commits. [Dependabot](../.github/dependabot.yml) groups weekly patch bumps of
direct Cargo dependencies and checks action updates weekly; minor and major
Cargo bumps arrive ungrouped monthly. Transitive advisories are covered by the
audit workflow's weekly scan.

## Application log

Knot records `tracing` events, and `log` records from its dependencies, in
`knot.log` in the platform log directory (`~/Library/Logs/Knot` on macOS, the
user state directory elsewhere), and on standard error when that is a terminal.
Run **Knot: Open Log** to open the file in the editor and **Knot: Reveal Log
Folder** to show the directory. At startup a `knot.log` of at least 5 MB becomes
`knot.1.log`, older files shift up, and `knot.9.log` is deleted, so the log
holds at most 10 files.

The level is `info`, with the `knot::perf` startup, document-open,
file-index, and frame-trace events off; `KNOT_LOG` takes an
[`EnvFilter` directive](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html),
such as `KNOT_LOG=knot::extension=debug,info`. Targets are `knot::<area>`. A
warning about something the user can fix in their settings or install uses the
target `knot::config`; a `font.family` that is not installed logs one such
warning per scope (`editor`, `terminal`) and family, naming the fallback drawn.
Each such warning also raises a [notice](architecture/workbench-and-lifecycle.md#notifications).
Every child process, whatever started it, logs its command line, directory, and
PID under `knot::process` when it spawns, and its exit code and duration when
it ends.
Failures are logged without a notice: a package's command, provider, or
callback that fails logs at `error` on `knot::extensions`, naming the package
and the task, and native I/O whose result nothing else reports logs at `warn`
on its subsystem's target (`knot::state`, `knot::files`, `knot::process`).
The writer runs off the foreground and is flushed when
Knot quits.

## Nightly releases

The [nightly workflow](../.github/workflows/nightly.yml) publishes an Apple
Silicon `Knot.app` as a GitHub prerelease and serves it through a Homebrew
cask. It runs daily at 21:00 UTC and on manual dispatch. A scheduled run
builds only when `main` has commits since the last nightly tag and CI is
green on the head commit, waiting for it; a manual run always builds, with an
input to skip the CI wait or the test suite. Every build gets a distinct
version, `nightly.YYYYMMDD.HHMM` in UTC, released under the tag
`nightly-YYYYMMDD-HHMM`, so `brew upgrade` picks up each run. The last seven
prereleases are kept; older ones are deleted with their tags. To cut a
nightly by hand, dispatch the workflow from the Actions tab.

The [Windows nightly workflow](../.github/workflows/nightly-windows.yml) is an
independent pipeline with the same triggers and build rules. It runs the full
test suite on Windows, and only if that passes it packages
`scripts/package-windows.ps1` (a `Knot` folder with the GUI editor as
`knot.exe` and the console launcher as `bin\knot.exe`, so `Knot\bin` is the
folder to put on `PATH`) and publishes it as its own prerelease, tagged
`windows-nightly-YYYYMMDD-HHMM`, with its own seven-release retention. A
manual run can skip the test suite. The two platforms never gate each other.

Each prerelease's notes list the `Release-note:` trailers of the commits since
the previous nightly, collected by `scripts/release-notes.sh` (unit-checked by
`scripts/test-release-notes.sh`). A commit that changes what a user sees,
whether it closes a plan or stands alone, carries one such trailer per change:
a single plain-language sentence with no item IDs or internal names. Commits
that change nothing user-visible carry none.

The version is compiled in as `KNOT_VERSION` (`knot --version` and `Knot:
About` show it with the short commit hash) and stamped as the bundle's
`CFBundleVersion`. The bundle is built by `scripts/build-macos-app.sh
--release`, ad-hoc signed, and zipped with a SHA-256 by
`scripts/package-macos-app.sh` (see the [macOS packaging
notes](../packaging/macos/README.md)).

The cask is rendered from
[`packaging/homebrew/knot@nightly.rb.in`](../packaging/homebrew/knot@nightly.rb.in)
by `scripts/render-cask.sh` (unit-checked by
`scripts/test-render-cask.sh`) and pushed to the separate
`knot-editor/homebrew-knot` tap with a deploy key, after `brew style` and
`brew audit --cask --online` pass on it. It installs `Knot.app`, links the
`knot` binary onto `PATH`, and clears the quarantine attribute on the
unsigned app. To install: `brew tap knot-editor/knot`, `brew trust
knot-editor/knot` (Homebrew 7 refuses casks from an untrusted tap), then
`brew install --cask knot@nightly`.

Building Knot requires Node.js and npm, with the pinned TypeScript toolchain
installed explicitly via `npm --prefix scripts/extensions ci --ignore-scripts
--no-audit --no-fund` (`just` runs this automatically through its private
`ext-deps` recipe when `node_modules/.package-lock.json` is missing or older
than `package-lock.json`, and CI installs it after `actions/setup-node`).
Bundled packages are compiled by the domain group crates
`knot-ext-languages`, `knot-ext-vcs`, `knot-ext-vim`, and `knot-ext-workbench`,
whose `build.rs` files call the `knot-bundled` helper. It verifies the
installed toolchain without mutating the source checkout, compiles a
crate's packages under `extensions/@knot` that have a `tsconfig.json` in one `tsc -b` pass (calling the
lockfile-pinned native TypeScript 7 binary directly, with a Node wrapper
fallback) through generated wrapper configs in Cargo's output directory, and
embeds the emitted modules with every package's `.scm` and `.jsonc` data files.
A code-free package, such as most `language-*` ones, is only a manifest,
`queries/`, and `test/`. The helper skips `tsc -b` when the crate's combined input
fingerprint (its package sources, manifests, data and `tsconfig.json` files, included shared
sources, the lockfile, `tsconfig.base.json`, `knot.d.ts`, and the files it references) is unchanged, and
wipes the generated output directory before rebuilding so removed sources never
linger. Source shared between bundled
packages lives in `extensions/lib/<name>/src`, which is not a package: a
consumer's `tsconfig.json` includes it and sets `rootDir` to `extensions`, so
the consumer emits `dist/@knot/<package>/src` (where its manifest's `main`
points) beside its own copy of `dist/lib/<name>/src`, and imports the library
by a relative path that resolves the same way in `dist` and in the sources. The `knot` library never depends on compiled packages
(`knot-app` hands them to `knot::run`), and none of the four domain group
crates depends on another (even in `dev-dependencies`), so a TypeScript edit
rebuilds and retests only its group crate and `knot-app`. Cross-domain package
integration tests live in `crates/knot-app/tests/`. A new
package joins the group of its domain, or starts a group crate. `knot-host`
compiles its own modules (`bootstrap`, `knot`, and `contract` in
`crates/knot-host/src/js`, strict TypeScript checked against `knot.d.ts`) the
same way, rerunning `tsc` when anything in that directory or the lockfile
changes; its `tsconfig.json` does not extend the package base, so package
settings never rebuild the host. The build joins `bootstrap` and its domain
modules in `src/js/bootstrap/` into one module, because every isolate loads
them. CI installs a pinned Node in
every job that builds Rust. On macOS, release builds also need the Metal
Toolchain, because gpui precompiles its shaders outside debug builds:
`xcodebuild -downloadComponent MetalToolchain`.

`scripts/check-extensions.sh`, run by `just ext` and in CI, uses `npm ci` to check
declarations, the host modules (which may not write `any` outside the native
bindings declaration), authoring samples, positive/negative type fixtures, and
every TypeScript package in one incremental `tsc -b` pass under gitignored
`scripts/extensions/.check-build/` with `noEmit: true` (invoking the native
TypeScript 7 binary directly), then runs the package tests and
the host's unit tests (`crates/knot-host/js-tests`, with the native bindings
stubbed) under `node:test` with an in-memory host (see the
[extension guide](extension-api/README.md#write-and-test-in-typescript)).
It does not use a global `tsc`. Runtime contracts still require Rust/V8 tests.
Files under a package's `test/fixtures` are test inputs and are not compiled;
The bundled language packages keep highlight fixtures there, checked by a Rust test that
highlights them with the bundled queries (see `crates/knot-ext-languages/tests/languages/highlights.rs`).
Packages keep behavior cases as JSONC topic files in `test/cases/`. A language
package's `comments.jsonc` lists comment toggling cases, which
`crates/knot-ext-languages/tests/languages/editing.rs` runs through the editor's toggle
commands; `indents.jsonc`, `brackets.jsonc`, and `folds.jsonc` list
indentation, bracket, and fold cases, which `indents.rs`,
`brackets.rs`, and `folds.rs` beside it run through an
editor without a window. `tests/languages/main.rs` runs all the language
topics as one test, which reports every topic's failures together.
`@knot/vim` keeps one file per topic, each its own
parallel test in `crates/knot-ext-vim/tests/vim/vim.rs`. Instead of the language
packages, the topics whose cases are syntax-aware register a minimal Rust
fixture language (indent, fold, text object, highlight, and bracket configuration) from
`post-init.js`; the others start with no languages.

Tests of bundled packages use only `knot::test_support` (feature
`test-support`), a driver that starts the real product with chosen packages
and reports what it shows as plain data, so they need none of the library's
internals. `test_support::cases` holds what every case runner shares:
discovery, parsing, the `KNOT_CASES` name filter, caret markers, generated
numbered texts, the key notation, and failure reports that name the file and
line of the case. `TestProduct` starts the packages without a window, and a
`TestEditor` types keys through the window's router. `TestEditor::load` shows
the next case in the same window, document, buffer, and editor, reset as fresh
ones would start: no history, anchors, dirty state, document settings,
scroll, folds, or completion survive, while extension key contexts and caret
shapes stay until the extension resets its own state; a run settles once the window holds no keys
and the extension pool is quiet, so keys that leave a command waiting on a
picker or prompt go in unsettled. `TestProduct::launch` starts the whole
application instead, with its launch window, which `TestWindow` drives
through keys and commands, and with package storage, recovery, and
the window record in files of its own, so a relaunch in the same process
restores what the previous run recorded. Its windows have no native window;
`launch_windowed` opens native ones. Each
Vim case starts from an empty clipboard and the package's hidden
`vim.reset`, which clears registers, their record, marks, and the last find,
and follows every editor afresh in normal mode, so case order does not
matter. A case may collapse `folds` before its keys
and expect them afterwards. Tests come in three tiers: plain `#[test]`s in
`knot-model` for anything that needs no gpui; headless product tests, the
default for application behavior, which run a window with no native window
and drive it through its key router and commands; and windowed tests, only
for rendering, pointer input, IME, in-place tree editing, native prompts, and
the window adapter. Product tests keep extension storage,
recovery, and the state database in memory, so each test starts empty; tests
that reopen a store as a restart would, and the stores' own tests, use
files.

Tests are deterministic, so one that passes locally passes on CI:

- No real clock moves anything a test observes. Product timers wait on gpui's
  fake clock, which only `test_support::advance(cx, duration)` moves, by a
  fixed amount, never inside a polling loop. Wall time is a hang guard and the
  wait for an event from a real thread (V8 worker, file watcher, git, PTY):
  wait for the event, not for a duration. Foreground logic reads time from the
  executor clock, not `Instant::now()`.
- Driver actions settle before returning; tests never call `run_until_parked`
  (`scripts/check-test-calls.sh` enforces it) and use `test_support::settle`, or
  `park` to hold a package's turn on purpose.
- Tests never call gpui's `add_window_view`, which leaks the application with
  the threads and processes it owns; the script rejects it too. Inside the
  `knot` library, the driver's `window_view` opens a window of one view.
- Tests press `secondary-` instead of `cmd-` or `super-`; the driver rejects
  the latter, since `cmd-` is super on Linux.
- Tests run git and shells isolated from the machine: no global or system git
  config, a fixed identity, and `GIT_OPTIONAL_LOCKS=0`. `test_support::git`
  holds that environment and the helpers, which assert the exit status, and
  the driver gives it to the processes extensions start. Rust tests
  never change their own process environment. Terminal tests that need a shell
  run `/bin/sh -c`, never `$SHELL`.
- Value waits use `test_support::wait_until_eq`, which reports the expected
  and last observed value. A test whose program is missing fails, never
  passes silently.
- CI never retries a failing test.

Tests run the code that ships. A test gate is `cfg(test)`,
`cfg(feature = "test-support")`, or a `cfg_attr` or `cfg!` of either:

- Behavior a test replaces is injected: the caller passes the value or the
  trait object.
- No gate sits inside a function body, including a match arm or a field of a
  struct literal.
- No gate chooses between two versions of an item, so none is negated.
- Gated items live in test modules. An owner that needs accessors has a
  `testing.rs` child module, which reads its private fields.

`scripts/check-test-gates.mjs`, part of `just lint`, rejects gates in bodies,
negated gates, and `cfg!` of a gate.

## libghostty-vt

`knot-terminal` links libghostty-vt statically. Its build script downloads the
prebuilt archive for the target from this repository's
`libghostty-vt-<version>` release with `curl`, checks it against the SHA-256
pinned in `crates/knot-terminal/build.rs`, and extracts it into Cargo's
output directory, so no build needs Zig. To build offline, or to try another
libghostty build, set `KNOT_LIBGHOSTTY_DIR` to an install prefix holding
`include/` and `lib/` (`zig build --prefix`). When `CARGO_NET_OFFLINE=true`
(such as `cargo --offline` or `--frozen`) and no archive is already cached in
`OUT_DIR`, the build script fails immediately with `KNOT_LIBGHOSTTY_DIR`
instructions instead of invoking `curl`.

V8 links simdutf and Highway in versions of its own, under the same symbol
names as libghostty's copies. The release archives therefore export only the
`ghostty_*` API, and the Windows archive is built without SIMD. A local build
linked into the app needs the workflow's Package step first.

The [libghostty workflow](../.github/workflows/libghostty.yml), dispatched by
hand with the libghostty-vt version and the Zig version its `build.zig.zon`
requires, builds the archives from the signed release tarballs and publishes
the release. To upgrade:

1. Dispatch the workflow with the new versions.
2. Update `VERSION` and the archive checksums in `build.rs` from the
   release's `.sha256` files.
3. Run `scripts/libghostty-bindings.sh` to regenerate `src/ffi.rs` (needs
   `cargo install bindgen-cli` and libclang), and commit the three together.

The [sanitize workflow](../.github/workflows/sanitize.yml) reads `VERSION` from
`crates/knot-terminal/build.rs` and `minimum_zig_version` from the tarball's
`build.zig.zon`, so updating `build.rs` updates the sanitizer build too.

## Tree-sitter grammars

`crates/knot-grammars` compiles each grammar from the generated C sources under
`crates/knot-grammars/grammars/<id>/`, so no grammar crate pins a `cc`
version. `grammars/sources.toml` records each grammar's repository, release
tag, and, for repositories holding several grammars, its subdirectory. To add
or update a grammar, edit its entry and run `scripts/vendor-grammar.py <id>`: it
fetches the tag and replaces the directory with its `parser.c`, `scanner.c`,
headers, and license. When the tag doesn't commit `parser.c`, it runs
`tree-sitter generate` (needs the tree-sitter CLI). Commit the result with any
query or editing-data changes the new grammar needs.

## Website

`website/` holds the static site served at <https://knot-editor.com>. It has no
build step: preview it with `python3 -m http.server -d website 8000`. The
[website workflow](../.github/workflows/pages.yml) publishes the folder to
GitHub Pages when a push to `main` changes it. The custom domain is configured
in the repository's Pages settings, with DNS records managed in Cloudflare.

## Manual terminal fixtures

`scripts/terminal-mouse-fixture.py` exercises terminal behavior that automated
tests cannot judge. Run it in a Knot terminal tab. It enables mouse reporting
and prints each decoded press, release, motion, and wheel report, for checking
cell coordinates over wide and combining text and Shift-held local selection.
`--tracking`, `--encoding`, and `--alternate` select the reporting mode, report
encoding, and alternate screen.
