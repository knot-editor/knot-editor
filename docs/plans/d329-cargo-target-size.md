# Keep the Cargo target folder from filling the disk

Status: 🚧 in progress. Roadmap item [D329](../roadmap.md).

## Goal

Keep two local worktrees sharing a Cargo build directory well under ~20 GB
instead of growing past 100 GB in days, without slowing down edit-build-test
cycles, affecting CI, or imposing local Cargo settings on other contributors.

## Design

- **Profile diet (shared across `dev` and `test`).** Set `debug = 0` on
  `[profile.dev.package."*"]` and `[profile.dev.package.knot-grammars]` in
  `Cargo.toml`, keeping `debug = "line-tables-only"` on workspace Rust crates.
  Both `dev` and `test` inherit `[profile.dev]`, so dependencies are compiled
  once while Knot backtraces retain file and line numbers and external crates
  keep symbol names. Keep `split-debuginfo = "unpacked"` on macOS so `dsymutil`
  never runs on incremental links.
- **Fewer linked test binaries.**
  - Drop `--benches` from `nextest` runs (`justfile`, CI, nightly workflows,
    `scripts/test-timings.py`): all five benches (`tree`, `keystroke`, `stages`,
    `files`, `buffer`) use `harness = false` Criterion harnesses, so `nextest`
    links them (including `tree`, ~200 MB with V8 and gpui) without running any
    tests in them, while `cargo clippy --workspace --all-targets` already
    type-checks them without linking.
  - Fold `tests/handler_linking.rs` into `crates/knot-app/tests/app/`: it links
    an entire ~200 MB V8+gpui binary just to run one 30-line inventory test
    without `cfg(test)` on `knot`, which `knot-app/tests/app` already satisfies
    (no `#[knot_handler]` is gated on `test-support`).
- **Layout-aware Node sweeper (`scripts/sweep-target.mjs`).** Cargo 1.100 uses
  the new `build/<pkg>/<hash>/{out,fingerprint}/` layout, where `cargo-sweep`
  (0.7.0) cleans 0 B and Cargo's `-Z gc` is still nightly-only; macOS
  `split-debuginfo = "unpacked"` also leaks `*.rcgu.o` files from previous
  incremental compilations inside active units (rustc #161824). A small,
  zero-dependency Node ES module (no new language beyond Rust/JS/Node) cleans
  `<build_directory>/debug/` in tens of milliseconds:
  1. **Superseded `.rcgu.o`/`.rcgu.dwo` sessions:** inside each
     `build/<pkg>/<hash>/out/`, group files matching
     `^.+?\.[^.]+\.([^.]+)\.rcgu\.(?:o|dwo)$` by their session token (covers
     macOS `.rcgu.o` and Linux `split-debuginfo = "unpacked"` `.rcgu.dwo`, and
     is a no-op on platforms that do not emit them); when more than one session
     exists, delete older sessions (ranked by newest file `mtimeMs`, keeping
     the newest session and any session modified within the grace window).
  2. **Empty hash directories:** remove empty `build/<pkg>/<hash>/` dirs.
  3. **Age pruning with weekend protection:** delete `build/<pkg>/<hash>/`
     older than 24 hours (workspace packages) or 7 days (third-party packages),
     preserving the newest hash per `(pkg, target)` (keyed by fingerprint
     `.json` basename) so returning after idle days does not force a cold
     rebuild, while keeping all hashes active in the last 24 hours so two
     worktrees never evict each other. Prune `incremental/<crate>-<hash>/`
     older than 24 hours, preserving the newest per `<crate>`.
  4. **Size cap:** if `<build_directory>/debug` still exceeds `--max-gb`
     (default 20 GB), evict remaining units and incremental caches oldest-first
     (workspace crates before third-party crates) until under budget.
  5. **Safety invariants:** resolve the directory from `cargo metadata`
     (`build_directory`, falling back to `target_directory`), skip anything
     modified within `--grace-minutes` (default 5 min) so concurrent builds in
     another worktree are never disturbed, and never delete `build/gn_out/`
     (where `v8`'s build script writes `librusty_v8.a`; see
     [ci.yml](../../.github/workflows/ci.yml)) while any `build/v8/*` unit
     remains.
- **Automatic invocation.** Add `just sweep` and run `scripts/sweep-target.mjs`
  at the end of `just test` (which `just check` runs).
- **Local shared `build.build-dir`.** Document in
  [docs/development.md](../development.md) how a developer with sibling
  worktrees can set `build.build-dir = "../target"` in a local
  `../.cargo/config.toml` (outside the repository, never committed) so worktrees
  share compiled dependencies while keeping per-worktree `target/debug/knot`,
  `Knot.app`, and `target/nextest/` separate.

## Exclusions

- Splitting `[profile.test]` from `[profile.dev]` (would double dependency
  builds) or disabling incremental compilation in tests (would slow edit
  cycles).
- Switching macOS `split-debuginfo` off `unpacked` (runs `dsymutil` on every
  link, slowing edits).
- Dynamic linking (`dylib`) for `knot` (incompatible with `inventory`
  link-time sections across crates).
- Merging the four `knot-ext-*` domain crates (their isolation is a validated
  choice in [crate boundaries](../decisions/platform.md#crate-boundaries)).
- Committing a repo-wide `.cargo/config.toml` with `build.build-dir` (depends
  on local directory layout and should not affect other users or CI).

## Deferred

- Retire `scripts/sweep-target.mjs` once Cargo stabilizes build-directory
  garbage collection (`-Z gc`) and rustc ships the fix for #161824.

## Checkpoints

### 1. 🚧 Profile diet and test binary trim

**Deliverables**
- Drop debuginfo on third-party crates and `knot-grammars` in `dev`.
- Stop building `harness = false` benchmarks during `nextest` runs.
- Fold `tests/handler_linking.rs` into `crates/knot-app/tests/app/`.

**Implementation context**
- `Cargo.toml`: add `[profile.dev.package."*"]` with `debug = 0`, and add
  `debug = 0` under the existing `[profile.dev.package.knot-grammars]`.
- Remove `--benches` from `justfile` (`test`), `.github/workflows/ci.yml`
  (`rust` job), `.github/workflows/nightly.yml`,
  `.github/workflows/nightly-windows.yml`, `scripts/test-timings.py`, and
  `docs/development.md`.
- Move `tests/handler_linking.rs` to `crates/knot-app/tests/app/handler_linking.rs`,
  wire `mod handler_linking;` in `crates/knot-app/tests/app/main.rs`, update
  the bootstrap path from `concat!(env!("CARGO_MANIFEST_DIR"), "/crates/knot-host/src/js/bootstrap")`
  to `concat!(env!("CARGO_MANIFEST_DIR"), "/../knot-host/src/js/bootstrap")`,
  and delete `tests/handler_linking.rs`.
- Update `.github/workflows/ci.yml` (`platforms` job) from
  `cargo test --locked --test handler_linking` to
  `cargo test --locked -p knot-app --test app product_library_links_every_facade_capability`.

**Tests:** `just check` (verifies `clippy --all-targets` still compiles all
benches, `nextest --workspace --tests` runs the moved `handler_linking` test,
and `actionlint` accepts the workflow edits).

**Review gate:** `just check`.

**Model:** Sonnet; small, mechanical profile, test-move, and workflow edits.

### 2. Layout-aware build-directory sweeper and unit tests

**Deliverables**
- Zero-dependency Node sweeper `scripts/sweep-target.mjs` for Cargo's
  `build/<pkg>/<hash>/` layout, `incremental/`, and macOS `.rcgu.o` sessions.
- `node:test` suite `scripts/test-sweep-target.mjs` run by `just check-ci-setup`
  and CI's `check-ci-setup` job.

**Implementation context**
- New `scripts/sweep-target.mjs` (`#!/usr/bin/env node`):
  - CLI flags: `--dir <path>`, `--workspace-pkg <name>` (repeatable, for tests),
    `--dry-run`, `--verbose`, `--max-gb <n>` (default `20`),
    `--workspace-hours <n>` (default `24`), `--dep-days <n>` (default `7`),
    `--grace-minutes <n>` (default `5`).
  - When `--dir` is omitted, query `cargo metadata --no-deps --format-version 1`
    for `build_directory ?? target_directory` and the set of workspace package
    names.
  - Export the core `sweep(options)` function so tests can call it directly
    against temp directories without spawning Cargo.
  - Implement the five rules in Design above (superseded `.rcgu.o` sessions,
    empty hash dirs, age pruning keeping the newest per `(pkg, target)` and
    per incremental crate, LRU `--max-gb` eviction favoring workspace units
    before deps, grace window, and `build/gn_out/` protection).
  - Exit 0 silently when `<dir>/debug` does not exist; tolerate `ENOENT`
    gracefully in case another process removes a file concurrently, and skip
    `EBUSY` / `EPERM` / `EACCES` per entry so locked executables or `.pdb`
    files on Windows never fail a test run.
- New `scripts/test-sweep-target.mjs` using `node:test` and `node:assert/strict`
  over `fs.mkdtempSync` fixtures (mirroring the style of
  `scripts/test-release-notes.sh` in `justfile` / `ci.yml`):
  - Superseded `.rcgu.o` removal preserves reused CGUs with older mtimes inside
    the newest session and leaves single-session or within-grace-window
    sessions untouched.
  - Age pruning removes old workspace and third-party hashes while keeping both
    worktrees' recent (<24h) hashes and keeping the sole newest hash per
    `(pkg, target)` even when older than 24h.
  - `incremental/<crate>-<hash>/` pruning keeps recent and newest-per-crate
    entries.
  - `build/gn_out/` is never removed while any `build/v8/*` unit remains.
  - `--max-gb` evicts oldest entries until under budget, and `--dry-run`
    reports removals without deleting files.
- Add `node --test scripts/test-sweep-target.mjs` to `check-ci-setup` in
  `justfile` and `.github/workflows/ci.yml` (adding the pinned
  `actions/setup-node` step used by the `rust` job to `check-ci-setup`).

**Tests:** `node --test scripts/test-sweep-target.mjs` and `just check-ci-setup`.

**Review gate:** `just check-ci-setup` and a dry run
`node scripts/sweep-target.mjs --dry-run --verbose` against the local build
directory.

**Model:** Sonnet; self-contained Node script with focused unit tests.

### 3. Wire `just sweep`, automatic cleanup, and local worktree docs

**Deliverables**
- `just sweep` recipe and automatic sweep at the end of `just test`.
- Documentation for `just sweep` and local shared `build.build-dir` in
  [docs/development.md](../development.md).

**Implementation context**
- `justfile`: add a `sweep` recipe (`node scripts/sweep-target.mjs`) and invoke
  `node scripts/sweep-target.mjs` at the end of the `test` recipe (so both
  `just test` and `just check` run it automatically).
- `docs/development.md`: note that `just test` / `just check` run
  `scripts/sweep-target.mjs` (and `just sweep` runs it directly), and document
  configuring `build.build-dir = "../target"` in a local, uncommitted
  `../.cargo/config.toml` when working with multiple git worktrees.

**Tests:** `just check`, followed by a second `cargo nextest run -p knot-core`
to confirm sweeping did not invalidate warm artifacts.

**Review gate:** `just sweep`, `just check`, and checking `du -sh` on the build
directory before and after.

**Model:** Sonnet; small `justfile` wiring and documentation update.
