# Faster bundled TS builds and workspace lint/dependency hygiene

Status: 🚧 approved, not started. Roadmap item [D313](../roadmap.md). Updates
[`knot-bundled`](../../crates/knot-bundled/src/build.rs),
[`knot-terminal/build.rs`](../../crates/knot-terminal/build.rs),
[`scripts/extensions/tasks.mjs`](../../scripts/extensions/tasks.mjs),
[`justfile`](../../justfile), [`Cargo.toml`](../../Cargo.toml),
[`crates/*/Cargo.toml`](../../crates),
[`deny.toml`](../../deny.toml), and the GitHub Actions workflows
([`ci.yml`](../../.github/workflows/ci.yml),
[`nightly.yml`](../../.github/workflows/nightly.yml),
[`nightly-windows.yml`](../../.github/workflows/nightly-windows.yml),
[`audit.yml`](../../.github/workflows/audit.yml)) alongside
[development.md](../development.md) and
[extension host decisions](../decisions/extension-host.md).

## Outcome

- Rebuilding bundled TypeScript packages or running `just ext` invokes the
  lockfile-pinned native TypeScript 7 (`tsgo`) binary directly in a single
  incremental `tsc -b` solution pass (~0.38 s cold across all 44 packages,
  ~0.02 s warm) instead of spawning 44 sequential Node wrapper processes.
- `cargo build` no longer mutates the source checkout (`knot-bundled`'s
  `build.rs` verifies `scripts/extensions/node_modules` instead of running
  `npm ci`), and `knot-terminal/build.rs` honors `CARGO_NET_OFFLINE=true`
  instead of shelling out to `curl` during offline builds.
- None of the four `knot-ext-*` domain crates (`languages`, `vcs`, `vim`,
  `workbench`) depends on another, even in `dev-dependencies`, so editing one
  domain rebuilds and retests only that crate and `knot-app`.
- Every workspace crate inherits a shared `[workspace.lints]` policy, external
  crate versions are centralized in `[workspace.dependencies]` (eliminating the
  direct `pollster` major-version split), and `audit.yml` gates Cargo and
  extension dependencies with `cargo-deny` (advisories, licenses, sources, and
  new duplicate crate bans) plus `npm audit`.

## Design

- **Hermetic `build.rs` and explicit extension toolchain installation:**
  - Remove `install_tools` (`npm ci` and `scripts/extensions/.npm-ci.lock`)
    from [`crates/knot-bundled/src/build.rs`](../../crates/knot-bundled/src/build.rs).
    Replace it with a read-only `verify_tools` check verifying that
    `scripts/extensions/node_modules/.package-lock.json` exists and its
    modification time is at least `scripts/extensions/package-lock.json`'s,
    panicking with `run: npm --prefix scripts/extensions ci` when missing or
    stale.
  - Add a private `ext-deps` recipe in [`justfile`](../../justfile) (running
    `npm --prefix scripts/extensions ci --ignore-scripts --no-audit --no-fund`
    only when `node_modules/.package-lock.json` is missing or older than
    `package-lock.json`) and depend on it from `lint`, `test`, `run`, `app`,
    and `app-release`. Add the explicit `npm --prefix scripts/extensions ci`
    step after `actions/setup-node` in `ci.yml` (`platforms`), `nightly.yml`
    (`tests`, `release`), and `nightly-windows.yml` (`tests`, `release`).
  - Keep `knot-terminal/build.rs`'s lazy `libghostty-vt` download for
    out-of-the-box `cargo run`, but watch `CARGO_NET_OFFLINE` and fail
    immediately with `KNOT_LIBGHOSTTY_DIR` instructions before invoking `curl`
    when `CARGO_NET_OFFLINE=true` (`cargo --offline` / `--frozen`).
- **Batched `tsc -b` over the native TypeScript 7 binary (`knot-bundled`, `tasks.mjs`):**
  - `scripts/extensions` pins TypeScript 7.0.2, whose `bin/tsc` is a Node
    launcher around `@typescript/typescript-<platform>-<arch>/lib/tsc[.exe]`.
    Resolve that native binary directly (mapping `macos`/`linux`/`windows` and
    `aarch64`/`x86_64` to `darwin`/`linux`/`win32` and `arm64`/`x64`, falling
    back to `node .../typescript/bin/tsc` on unmapped hosts) in both
    `knot-bundled` (`compile_packages` and `compile_host_modules`) and
    `scripts/extensions/tasks.mjs` (via `#getExePath`).
  - Because `tsc -b` rejects `--outDir` on the command line and the git
    checkout must stay clean of `dist/` and `.tsbuildinfo`, `compile_packages`
    generates a thin wrapper config at
    `OUT_DIR/extensions/<name>/tsconfig.json` (`"extends"` the package's
    `tsconfig.json`, sets `"outDir"` to `OUT_DIR/extensions/<name>/dist`,
    `"incremental": true`, and `"tsBuildInfoFile"` in `OUT_DIR`) plus a
    solution config at `OUT_DIR/extensions/tsconfig.json` referencing every
    package of the group crate.
  - Record each package's sorted `.ts` input path list at
    `OUT_DIR/extensions/<name>/sources.list`; when a file is deleted or
    renamed, clear that package's `dist/` and `.tsbuildinfo` before running
    `tsc -b` so removed modules never linger in `BundledSource::sources`. Skip
    spawning `tsc -b` altogether when the crate's combined input fingerprint is
    unchanged.
  - Mirror the generated solution config in `scripts/extensions/tasks.mjs`
    (`check` task) under gitignored `scripts/extensions/.check-build/` with
    `"noEmit": true` and `"incremental": true`, replacing the 44-process loop
    with one `tsc -b` call.
  - Leave `knot.d.ts` unsplit in this item: [D310](../roadmap.md) owns domain
    modularization of `knot.d.ts` alongside `bootstrap.ts` and `handlers.rs`,
    [D314](../roadmap.md) moves the 24 static `language-*` packages to
    declarative `knot.jsonc` contributions, and cold `tsgo -b` already compiles
    all 44 packages in under 0.4 s.
- **Zero cross-crate `knot-ext-*` test coupling:**
  - `knot-ext-workbench`: drop `knot-ext-languages` from `dev-dependencies`;
    register minimal inline language fixtures via `post_init` in `words.rs` and
    `outline.rs` (matching `knot-ext-vim`'s `LANGUAGE_FIXTURE` pattern).
  - `knot-ext-vcs`: drop `knot-ext-workbench` from `dev-dependencies` and move
    the four Explorer / Search Everywhere integration tests (`watch.rs`,
    `decorations.rs`, `log_view.rs`) into `crates/knot-app/tests/`.
  - `knot-ext-vim`: drop `knot-ext-languages`, `knot-ext-vcs`, and
    `knot-ext-workbench` from `dev-dependencies`. Run Vim's own suite against
    `knot_ext_vim::PACKAGES` alone (`@knot/search-everywhere` and
    `@knot/bookmarks` are `optional` in `extensions/@knot/vim/knot.jsonc`, and
    every `marks.jsonc` case runs on an untitled buffer), deleting
    `start_without_bookmarks` and `INERT_BOOKMARKS`. Move the cross-package
    integration tests (Bookmarks file marks, `:e` file completion with
    `@knot/search-everywhere`, Chrome/Projects request-budget test, VCS diff
    tests, and bundled Markdown/HTML tests) into `crates/knot-app/tests/`,
    which already links all four group crates.
- **Workspace lints, dependency consolidation, and `cargo-deny` / `npm audit`:**
  - Add `[workspace.lints.rust]` (`unsafe_op_in_unsafe_fn = "deny"`,
    `unused_lifetimes = "warn"`, `unused_macro_rules = "warn"`,
    `unused_qualifications = "warn"`) and `[workspace.lints.clippy]`
    (`dbg_macro = "warn"`, `todo = "warn"`,
    `undocumented_unsafe_blocks = "warn"`, `unimplemented = "warn"`) to root
    `Cargo.toml`, with `[lints] workspace = true` in the root package and all
    16 `crates/*/Cargo.toml` manifests (allowing `undocumented_unsafe_blocks`
    on generated `knot-terminal::ffi` and adding `// SAFETY:` comments to
    remaining undocumented `unsafe` blocks).
  - Move crate-local external version pins (`criterion`, `proptest`,
    `tree-sitter-language`, `cc`) into `[workspace.dependencies]` and downgrade
    `pollster` from `"1"` to `"0.4"` (matching `gpui 0.3.0`) plus any safe
    semver-compatible `cargo update -p` consolidations that do not touch pinned
    `gpui`.
  - Add [`deny.toml`](../../deny.toml) configuring `advisories`, `licenses`
    (allowing permissive and `GPL-3.0-or-later`-compatible licenses used in the
    tree), `sources` (`unknown-registry = "deny"`, `unknown-git = "deny"`,
    allowing the `zed-xim` patch repository), and `bans`
    (`multiple-versions = "deny"` with an explicit `skip` list of the remaining
    upstream transitive duplicates from `gpui`, `wry`, `gtk`, and `v8`, so any
    newly introduced duplicate fails CI).
  - Replace `cargo-audit` in [`.github/workflows/audit.yml`](../../.github/workflows/audit.yml)
    with `cargo-deny check` and `npm --prefix scripts/extensions audit`,
    expanding path triggers to include `deny.toml` and
    `scripts/extensions/package-lock.json`.

## Exclusions

- Splitting `knot.d.ts` into per-domain `.d.ts` files (owned by
  [D310](../roadmap.md)) or converting `language-*` packages to static manifest
  contributions (owned by [D314](../roadmap.md)).
- Eliminating upstream transitive crate duplicates locked by pinned
  `gpui = "=0.3.0"`, `wry`, `gtk`, or `v8`.
- Removing `knot-terminal/build.rs`'s online download fallback when
  `CARGO_NET_OFFLINE` is unset.

## Release notes

None: build scripts, test crate boundaries, workspace lints, and CI audits make
no user-visible product change, so commits carry no `Release-note:` trailer.

## Deferred decisions

- Domain modularization and potential schema generation for `knot.d.ts`
  ([D310](../roadmap.md)).
- Declarative static contributions in `knot.jsonc` ([D314](../roadmap.md)).

## Checkpoints

### 1. 🚧 Keep `build.rs` offline-safe and make extension tool setup explicit

Stop running `npm ci` inside `knot-bundled`'s build script, wire explicit
`scripts/extensions` setup into `justfile` and CI workflows, and make
`knot-terminal/build.rs` honor `CARGO_NET_OFFLINE=true`.

- **Model:** Gemini Helium — localized `build.rs`, `justfile`, and workflow edits.
- **Implementation context:**
  - Modify [`crates/knot-bundled/src/build.rs`](../../crates/knot-bundled/src/build.rs):
    replace `install_tools` (lines 175–201) with `verify_tools(tools: &Path)`,
    checking that `tools.join("node_modules/.package-lock.json")` exists and its
    `modified()` timestamp is `>= tools.join("package-lock.json")` (falling
    back to existence check if filesystem mtimes are equal), panicking with
    `"extension toolchain in scripts/extensions is missing or stale; run: npm --prefix scripts/extensions ci"`.
    Remove `.npm-ci.lock` creation. Add a unit test in `build::tests` covering
    missing vs current `node_modules/.package-lock.json` in a temp directory.
  - Modify [`crates/knot-terminal/build.rs`](../../crates/knot-terminal/build.rs):
    emit `println!("cargo:rerun-if-env-changed=CARGO_NET_OFFLINE");` in `main()`.
    In `download` (after checking the `.sha256` stamp in `OUT_DIR`), check
    `env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")` and panic with a
    message naming `KNOT_LIBGHOSTTY_DIR` before spawning `curl`.
  - Modify [`justfile`](../../justfile): add a helper recipe (or script check)
    `ext-deps` that runs `npm --prefix scripts/extensions ci --ignore-scripts --no-audit --no-fund`
    when `scripts/extensions/node_modules/.package-lock.json` is missing or
    older than `scripts/extensions/package-lock.json`, and add `ext-deps` as a
    prerequisite of `lint`, `test`, `run`, `app`, and `app-release`.
  - Modify [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)
    (`platforms` job),
    [`.github/workflows/nightly.yml`](../../.github/workflows/nightly.yml)
    (`tests` and `release` jobs), and
    [`.github/workflows/nightly-windows.yml`](../../.github/workflows/nightly-windows.yml)
    (`tests` and `release` jobs): add an `Install extension toolchain` step
    running `npm --prefix scripts/extensions ci --ignore-scripts --no-audit --no-fund`
    after `actions/setup-node`. (`ci.yml`'s `rust` job already runs
    `scripts/check-extensions.sh` before Cargo.)
- **Validation:** Run `just check` (including `actionlint` via
  `just check-ci-setup`) and verify `CARGO_NET_OFFLINE=true cargo check --locked -p knot-terminal`
  succeeds when cached and fails cleanly without spawning `curl` when pointed
  at a fresh `CARGO_TARGET_DIR`.
- **Review gate:** Review the `build.rs`, `justfile`, and workflow diffs.

### 2. Switch bundled TypeScript compilation and `just ext` to batched `tsc -b`

Compile each group crate's bundled packages in one incremental `tsc -b` pass
using the native TypeScript 7 binary and generated wrapper `tsconfig.json`s in
`OUT_DIR`, and batch `scripts/extensions/tasks.mjs check` the same way.

- **Model:** Gemini Helium — self-contained build-script and Node tooling refactor.
- **Implementation context:**
  - Modify [`crates/knot-bundled/src/build.rs`](../../crates/knot-bundled/src/build.rs):
    - Add `resolve_tsc(tools: &Path) -> (PathBuf, Vec<OsString>)`: look up
      `tools.join(format!("node_modules/@typescript/typescript-{os}-{arch}/lib/{bin}"))`
      (`macos` -> `"darwin"`, `linux` -> `"linux"`, `windows` -> `"win32"`;
      `aarch64` -> `"arm64"`, `x86_64` -> `"x64"`; `tsc.exe` on Windows, `tsc`
      elsewhere), falling back to `("node", [tools/node_modules/typescript/bin/tsc])`
      when that file is absent. Use it in both `compile_packages` and
      `compile_host_modules`.
    - In `compile_packages`: compute one combined crate fingerprint across
      `shared` inputs plus every package's `src`, `tsconfig.json`, and
      `library_sources`, stored at `out.join("extensions.fingerprint")`. Also
      collect each package's sorted `.ts` file list (from `src` and
      `library_sources`) and compare against
      `out.join("extensions").join(name).join("sources.list")`; if a previously
      recorded `.ts` path disappeared or all `dist` outputs are missing, remove
      that package's `dist` directory and `tsconfig.tsbuildinfo`. Write
      `out.join("extensions").join(name).join("tsconfig.json")` extending the
      package's `tsconfig.json` with `"outDir"`, `"incremental": true`, and
      `"tsBuildInfoFile"`, write `out.join("extensions/tsconfig.json")` with
      `"files": []` and `"references"` to all `packages`, and invoke `tsc -b`
      once when the crate fingerprint is stale or any `dist` is missing.
    - Add unit tests in `build::tests` verifying wrapper generation, incremental
      rebuild on edit, and stale `.js` removal when a `.ts` source file is
      deleted.
  - Modify [`scripts/extensions/tasks.mjs`](../../scripts/extensions/tasks.mjs)
    and [`.gitignore`](../../.gitignore):
    - Import `getExePath` from `./node_modules/typescript/lib/getExePath.js` so
      `compile(...)` spawns the native `tsc` binary directly instead of a child
      `process.execPath` Node wrapper.
    - In `task === "check"`, generate `.check-build/<scope>/<name>/tsconfig.json`
      (`"extends"` package `tsconfig.json`, `"noEmit": true`,
      `"incremental": true`, `"tsBuildInfoFile"`) and `.check-build/tsconfig.json`
      referencing all `packages()`, then run one `compile("-b", ...)` instead of
      looping over `packages()`. Add `scripts/extensions/.check-build/` to
      `.gitignore`.
- **Validation:** Run `just check` and time cold vs warm `just ext` and touched
  `knot-ext-*` rebuilds.
- **Review gate:** Inspect the `knot-bundled`, `tasks.mjs`, and `.gitignore`
  diffs and confirm `just check` passes cleanly.

### 3. Remove cross-crate `knot-ext-*` test coupling

Drop every `knot-ext-*` `dev-dependency` from `knot-ext-workbench`,
`knot-ext-vcs`, and `knot-ext-vim`, using inline language fixtures for unit
behavior and moving cross-domain package integration tests into `knot-app`.

- **Model:** Gemini Carbon — multi-crate test extraction and fixture setup across four integration suites.
- **Implementation context:**
  - `knot-ext-workbench`:
    - Remove `knot-ext-languages` from
      [`crates/knot-ext-workbench/Cargo.toml`](../../crates/knot-ext-workbench/Cargo.toml).
    - Modify [`crates/knot-ext-workbench/tests/workbench/words.rs`](../../crates/knot-ext-workbench/tests/workbench/words.rs)
      and [`crates/knot-ext-workbench/tests/workbench/outline.rs`](../../crates/knot-ext-workbench/tests/workbench/outline.rs)
      to start only the needed `knot_ext_workbench::PACKAGES` entry with
      `TestProduct::start_with_post_init`, registering minimal `rust` (with
      `symbols` query in `outline.rs`) and `python` languages inline in
      `post_init` as `LANGUAGE_FIXTURE` in `knot-ext-vim` does.
  - `knot-ext-vcs`:
    - Remove `knot-ext-workbench` from
      [`crates/knot-ext-vcs/Cargo.toml`](../../crates/knot-ext-vcs/Cargo.toml)
      and `workbench_package` from
      [`crates/knot-ext-vcs/tests/vcs/fake.rs`](../../crates/knot-ext-vcs/tests/vcs/fake.rs).
    - Move the Explorer and Search Everywhere integration tests out of
      [`watch.rs`](../../crates/knot-ext-vcs/tests/vcs/watch.rs) (`explore` and
      its Explorer-dependent tests),
      [`decorations.rs`](../../crates/knot-ext-vcs/tests/vcs/decorations.rs)
      (Explorer tree decoration checks; keep tab-only decoration checks in
      `knot-ext-vcs` if any do not use Explorer), and
      [`log_view.rs`](../../crates/knot-ext-vcs/tests/vcs/log_view.rs)
      (`the_palette_finds_the_log_as_git_log`,
      `the_menu_of_a_file_in_the_explorer_shows_its_history`) into a new
      integration test target under
      [`crates/knot-app/tests/`](../../crates/knot-app/tests/) (adding
      `serde_json`, `tempfile`, and `url` to `crates/knot-app/Cargo.toml`
      `[dev-dependencies]` as needed).
  - `knot-ext-vim`:
    - Remove `knot-ext-languages`, `knot-ext-vcs`, and `knot-ext-workbench`
      from [`crates/knot-ext-vim/Cargo.toml`](../../crates/knot-ext-vim/Cargo.toml).
    - In [`crates/knot-ext-vim/tests/vim/vim.rs`](../../crates/knot-ext-vim/tests/vim/vim.rs):
      change `packages()` to return `knot_ext_vim::PACKAGES` directly and
      remove `vim_and_requirements`, `start_without_bookmarks`, and
      `INERT_BOOKMARKS`. Keep all 14 `topics!` suites and pure Vim tests in
      `knot-ext-vim` (and keep non-Search-Everywhere `:e` / `:w` / `:sav` /
      `INERT_GO_TO_FILE` / `mA` / completion tests in
      [`edit.rs`](../../crates/knot-ext-vim/tests/vim/edit.rs)).
    - Move the cross-domain Vim tests into `crates/knot-app/tests/` (e.g.
      `crates/knot-app/tests/vim_integrations.rs`): the `@knot/search-everywhere`
      `:e` completion tests from `edit.rs`, plus the `@knot/bookmarks`
      file-mark tests (`a_global_mark_jumps_to_another_file...`,
      `lowercase_marks_belong_to_their_file...`,
      `delmarks_removes_the_bookmarks_of_its_marks`,
      `marks_lists_the_marks_and_a_row_jumps_to_its_mark`), the
      `@knot/language-markdown` and `@knot/language-html` tests
      (`a_visual_put_of_a_url...`, `tag_objects_read_the_bundled_html_language`),
      the `@knot/vcs` / `@knot/diff` tests (`show_diff` and the six `vim_*diff*`
      tests), and `a_key_costs_a_bounded_number_of_requests_across_extensions`.
- **Validation:** Confirm `cargo tree -p knot-ext-vim -p knot-ext-vcs -p knot-ext-workbench -p knot-ext-languages --edges all`
  shows zero edges between `knot-ext-*` crates, and run `just check` verifying
  total test coverage is preserved.
- **Review gate:** Review the moved integration tests in `crates/knot-app/tests/`
  and the simplified `knot-ext-*` test targets.

### 4. Add `[workspace.lints]` across all workspace crates

Define shared Rust and Clippy lints in root `Cargo.toml`, opt every crate into
`[lints] workspace = true`, and fix all resulting warnings across the
workspace.

- **Model:** Gemini Carbon — workspace-wide `// SAFETY:` audit and lint cleanup across 17 crates.
- **Implementation context:**
  - Modify [`Cargo.toml`](../../Cargo.toml): add `[lints] workspace = true` on
    the root `knot` package and add:
    - `[workspace.lints.rust]`: `unsafe_op_in_unsafe_fn = "deny"`,
      `unused_lifetimes = "warn"`, `unused_macro_rules = "warn"`,
      `unused_qualifications = "warn"`.
    - `[workspace.lints.clippy]`: `dbg_macro = "warn"`, `todo = "warn"`,
      `undocumented_unsafe_blocks = "warn"`, `unimplemented = "warn"`.
  - Modify all 16 [`crates/*/Cargo.toml`](../../crates) files to add
    `[lints]\nworkspace = true`.
  - In [`crates/knot-terminal/src/lib.rs`](../../crates/knot-terminal/src/lib.rs),
    add `clippy::undocumented_unsafe_blocks` (and `unused_qualifications` if
    bindgen emits any) to the `#[allow(...)]` attribute on generated `pub mod ffi;`.
  - Add concise, accurate `// SAFETY:` comments to remaining undocumented
    `unsafe` blocks across `src/` and `crates/` (primarily platform/FFI sites
    in `knot-webview`, `knot-terminal`, `knot-process`, and `src/app`), and
    clean up any `unused_qualifications` / `unused_lifetimes` /
    `unused_macro_rules` hits reported by `cargo clippy --workspace --all-targets`.
- **Validation:** Run `just check` (including
  `cargo clippy --locked --workspace --all-targets -- -D warnings`).
- **Review gate:** Review the `[workspace.lints]` table and `// SAFETY:`
  additions across crates.

### 5. Trim duplicate dependencies, add `cargo-deny` and `npm audit`, and update docs

Centralize external dependencies, drop the `pollster 1` duplicate, replace
`cargo-audit` in `audit.yml` with `cargo-deny check` and `npm audit`, update
durable documentation, and retire this plan and D313.

- **Model:** Gemini Helium — Cargo manifest/lockfile hygiene, `deny.toml` + `audit.yml` config, and documentation updates.
- **Implementation context:**
  - Modify [`Cargo.toml`](../../Cargo.toml),
    [`crates/knot-core/Cargo.toml`](../../crates/knot-core/Cargo.toml),
    [`crates/knot-grammars/Cargo.toml`](../../crates/knot-grammars/Cargo.toml),
    and [`crates/knot-model/Cargo.toml`](../../crates/knot-model/Cargo.toml):
    - Centralize `criterion = "0.8"`, `proptest = "1"`,
      `tree-sitter-language = "0.1"`, and
      `cc = { version = "1", features = ["parallel"] }` in
      `[workspace.dependencies]` and reference them via `{ workspace = true }`.
    - Change `pollster = "1"` in `[workspace.dependencies]` to `pollster = "0.4"`
      (matching `gpui 0.3.0`; `pollster::block_on` is unchanged) and update
      `Cargo.lock` (`cargo update -p pollster`), plus any safe semver-compatible
      `cargo update -p <dup>` consolidations that unify duplicate versions
      without touching pinned `gpui = "=0.3.0"`.
  - Create [`deny.toml`](../../deny.toml):
    - `[graph]`: `all-features = true` and targets covering
      `aarch64-apple-darwin`, `x86_64-apple-darwin`,
      `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, and
      `x86_64-pc-windows-msvc` so platform-specific dependencies are checked on
      Ubuntu CI.
    - `[advisories]`: deny vulnerabilities and unmaintained/yanked crates (with
      only explicit, documented exceptions if an upstream transitive dep
      currently requires one).
    - `[licenses]`: allow permissive and `GPL-3.0-or-later`-compatible SPDX
      identifiers present in the dependency graph.
    - `[sources]`: `unknown-registry = "deny"`, `unknown-git = "deny"`,
      `allow-git = ["https://github.com/zed-industries/xim-rs.git"]`.
    - `[bans]`: `multiple-versions = "deny"`, `wildcards = "deny"`, with an
      explicit `skip` list for the remaining upstream transitive duplicates
      locked by `gpui`, `wry`, `gtk`, and `v8`.
  - Modify [`.github/workflows/audit.yml`](../../.github/workflows/audit.yml):
    - Add `deny.toml` and `scripts/extensions/package-lock.json` to `on.push.paths`
      and `on.pull_request.paths`.
    - Install `cargo-deny` (via pinned `taiki-e/install-action` from `ci.yml`
      or `EmbarkStudios/cargo-deny-action` / `cargo install --locked cargo-deny`)
      and Node 24 (`actions/setup-node` pinned SHA from `ci.yml`), then run
      `cargo deny check` and `npm --prefix scripts/extensions audit`.
  - Update [`docs/development.md`](../development.md):
    - Document explicit `npm --prefix scripts/extensions ci` (and `just`
      auto-setup), batched `tsc -b` over native TypeScript 7,
      `CARGO_NET_OFFLINE` behavior for `libghostty-vt`, `[workspace.lints]`,
      and `cargo-deny` + `npm audit` in `audit.yml`.
  - Update [`docs/decisions/extension-host.md`](../decisions/extension-host.md)
    (`## Extension authoring and tests`): record batched `tsc -b` into `OUT_DIR`
    over a read-only checkout (instead of `build.rs`-run `npm ci` and per-package
    `tsc` processes) and why cross-domain package tests live in `knot-app` so
    domain group crates stay independent.
  - Remove `docs/plans/d313-bundled-ts-builds-and-workspace-hygiene.md` and
    remove D313 from [`docs/roadmap.md`](../roadmap.md) (`Next up` and
    `Architecture and technical debt`).
- **Validation:** Run `cargo deny check`, `npm --prefix scripts/extensions audit`,
  and `just check`.
- **Review gate:** Inspect `deny.toml`, `Cargo.lock` duplicate reduction,
  `audit.yml`, and the documentation updates.
