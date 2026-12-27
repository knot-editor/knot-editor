# Declarative manifest contributions and code-free packages

Status: 🚧 approved, not started. Roadmap item [D314](../roadmap.md). Updates
[`knot-model::extensions::package`](../../crates/knot-model/src/extensions/package.rs),
[`knot-model::commands::keymaps`](../../crates/knot-model/src/commands/keymaps/presets.rs),
[`knot-bundled`](../../crates/knot-bundled/src/build.rs),
[`src/app/extensions/bundled.rs`](../../src/app/extensions/bundled.rs),
[`src/app/extensions/host.rs`](../../src/app/extensions/host.rs),
the 24 bundled [`@knot/language-*`](../../extensions/@knot) packages,
[`@knot/themes`](../../extensions/@knot/themes), and
[`@knot/keymaps`](../../extensions/@knot/keymaps), alongside
[`knot.schema.json`](../schemas/knot.schema.json),
[`extension-api/`](../extension-api/README.md),
[`architecture/`](../architecture.md), and [`decisions/`](../decisions.md).

## Outcome

- Extension manifests (`knot.jsonc`) can omit `main` and declare static
  `contributes` (`colors`, `icons`, `languages`, `themes`, and `keymapPresets`)
  referencing package-local `.scm` query files and `.jsonc` data files.
- The 23 pure `@knot/language-*` packages drop their TypeScript sources, `tsc`
  build pass, and V8 isolates (~1.2 MiB resident memory per isolate and 23 of
  44 startup isolates removed); `@knot/language-markdown`, `@knot/themes`, and
  `@knot/keymaps` move their static language, icon, color, theme, and preset
  definitions to `knot.jsonc` and `.scm` / `.jsonc` files while keeping `main`
  only for their runtime handlers and pre-[D290](../roadmap.md) storage
  restoration.
- Declarative contributions register natively under each admitted package's
  lifecycle in dependency order before `post-init` runs, and tear down or
  live-reload cleanly on failure rollback, entitlement revocation, and
  `Developer: Restart Extension…`.

## Design

- **Optional `main` and package data files (`knot-model::extensions::package`, `knot-bundled`):**
  - `Manifest.main` becomes `Option<String>`. A valid manifest must declare
    `main`, non-empty `contributes`, or both; declaring `contract` or
    `entitlements` without `main` is a manifest validation error because a
    code-free package runs no isolate to serve contracts or exercise
    entitlements.
  - Package discovery (`discover` and `bundled_package`) resolves relative paths
    named by `contributes` (`.scm` query files and `.jsonc` theme or preset
    files) under the same normalized, package-contained path rules as `main`
    (no leading `/`, `..`, backslashes, or symlinks escaping the canonical
    package root).
  - `BundledSource` gains an embedded `data: &'static [(&'static str, &'static str)]`
    slice for package-relative `.scm` and `.jsonc` data files (excluding
    `knot.jsonc`, `tsconfig.json`, and `test/`). `knot_bundled::build::compile_packages`
    fingerprints `knot.jsonc`, data files, and `src/` (when present), generates
    `tsc -b` wrapper configs only for packages that have a `tsconfig.json`, and
    skips `tsc -b` altogether when a crate has no TypeScript packages.
- **Declarative `contributes` vocabulary (`knot.jsonc`):**
  - `colors`: list of `{ key, description, defaults: { dark, light } }`, parsed
    into `ColorDefinition` through `knot_model::themes::color_default` (non-empty
    key, `#rrggbb` / `#rrggbbaa` or another color key).
  - `icons`: map of icon name to `knot_model::icons::IconSpec`
    (`{ lucide, color? }` or `{ svg, color? }`), validated with
    `IconSpec::definition` during discovery and `app::icons::glyph_exists` at
    foreground admission.
  - `languages`: list of language entries matching `LanguageDefinition`
    (`id`, `name`, `grammar`, `fileNames`, `fileExtensions`, `interpreters`,
    `queries`, `comments`, `brackets`, `autoCloseBefore`, `settings`), except
    each `queries` field (`highlights`, `injections`, `indents`, `folds`,
    `symbols`, `textobjects`) is a relative `.scm` file path or a non-empty list
    of relative `.scm` file paths concatenated with `"\n"` in order (supporting
    shared fragments such as `@knot/language-typescript`'s `ecma` and `jsx`
    queries without a build step).
  - `themes`: list of relative `.jsonc` file paths, each parsed as a
    `ThemeDefinition` and checked with `ThemeDefinition::invalid_value` and
    `unknown_capture` during discovery.
  - `keymapPresets`: list of relative `.jsonc` file paths, each parsed as a
    `KeymapPresetSpec` in `knot_model::commands::keymaps::presets`:
    `{ name, title, base?: "knot", bindings?, macos?, windows?, linux? }`.
    - Only `"knot"` is accepted as `base` (no chained preset inheritance,
      preserving [commands and settings decisions](../decisions/commands-and-settings.md#commands-and-keymaps)).
    - `secondary-` in any entry's `key` expands to `cmd-` on macOS and `ctrl-`
      on Windows and Linux, matching `knot_preset`.
    - With `"base": "knot"`, resolution starts from the platform's native Knot
      preset, replaces any entry matching `(canonical_key, view, context)` from
      `bindings` followed by the active platform's list (`macos`, `windows`, or
      `linux`), and drops entries with `command: null` (matching `@knot/keymaps`'s
      existing `derive` semantics). Without `base`, `command: null` is rejected.
- **Admission, ordering, rollback, and restart (`src/app/extensions/host.rs`):**
  - Declarative parsing and structural validation run during background package
    discovery, so malformed files fail discovery with a `PackageDiagnostic`
    naming the relative file and cause before touching foreground state.
  - Before `DependencyPlan` steps through admitted packages, declarative
    `LanguageDefinition::compile()` work runs in parallel on
    `cx.background_executor()`, keeping tree-sitter query compilation off the
    foreground and spread across worker threads while preserving deterministic
    registration order.
  - For each ready package in `DependencyPlan` order (before `post-init` runs),
    the host allocates its `ExtensionKey` (`ExtensionId`,
    `ExtensionLifecycleId(1)`), commits its declarative contributions on the
    foreground (`colors`, `icons`, `languages` with `check_language_defaults`
    and `add_language_defaults`, `themes`, and `keymapPresets`), and then — only
    when `main` is present — builds its `ModuleGraph`, binds `StorageOwner`, and
    loads its V8 isolate.
  - If any query compile, foreground check (duplicate color or default icon,
    unknown Lucide glyph, undefined setting in language defaults), or `main`
    evaluation fails, `StartupAttempt` rollback runs `remove_lifecycle(key, cx)`
    (and `pool.unload(key)` when an isolate started), leaving zero partial
    registrations and failing dependents as today.
  - Code-free packages (`main: None`) allocate no isolate (`Show Extension Memory`
    lists only live V8 capsules), appear under `Loaded` in
    `Show Extension Startup Report`, and reload their manifest and data files
    through `Developer: Restart Extension…`.
- **Bundled package and test migration:**
  - All 23 pure `@knot/language-*` packages move their queries into
    `queries/*.scm` and their language, color, and file-icon definitions into
    `knot.jsonc`, removing `src/`, `tsconfig.json`, and `test/languages.test.ts`
    while keeping `test/cases/` and `test/fixtures/`. `@knot/language-markdown`
    moves its `markdown` (including `"settings": { "editor.softWrap": true }`)
    and `markdown_inline` definitions, color, and icons into `knot.jsonc` +
    `queries/*.scm`, keeping `main` solely for `pasteContract` and
    `startPreviews`.
  - `@knot/themes` and `@knot/keymaps` move their 10 theme objects and 2
    derived presets (`vscode`, `intellij`) into `themes/*.jsonc` and
    `presets/*.jsonc`, keeping `main` for their picker commands and pre-D290
    `storage.read` restoration.
  - Static language, theme, and preset invariants move from the fake JS host
    (`scripts/extensions/testing/languages.ts`, `themes.test.ts`,
    `vscode.test.ts`, `intellij.test.ts`) into Rust tests in
    `knot-ext-languages`, `knot-ext-workbench`, and `knot-model`, where the
    real compiled-in grammars, capture table, native color keys, and Knot
    preset live.

## Exclusions

- On-demand V8 isolate wakeup (`activationEvents`: `onCommand`, `onContract`,
  `onLanguage:<id>`) and declarative `commands`, `keybindings`, `menus`, and
  `settings` definitions where JS later attaches handlers — split into
  [D317](../roadmap.md).
- Declarative `views` and `onView` — rejected to avoid splitting a view's
  lifecycle between a manifest shell and a later imperative provider binding.
- Removing `@knot/themes` and `@knot/keymaps` startup `storage.read` shims —
  owned by [D290](../roadmap.md).
- Runtime WASM grammar loading from third-party packages ([D065](../roadmap.md)).

## Release notes

- Release-note: Extensions can declare languages, themes, keymap presets, icons, and color keys in knot.jsonc without a JavaScript entry point, speeding up startup and lowering memory use.

## Deferred decisions

- Lazy V8 isolate activation (`onCommand`, `onContract`, `onLanguage:<id>`) and
  declarative `commands`, `keybindings`, `menus`, and `settings` definitions
  ([D317](../roadmap.md)).
- Replacing `@knot/themes` and `@knot/keymaps` extension-storage selection
  records with persisted user settings ([D290](../roadmap.md)).

## Checkpoints

### 1. Manifest `contributes` model, preset derivation, and `knot-bundled` data files

Make `main` optional, parse and validate declarative `contributes` and
`"base": "knot"` keymap presets in `knot-model`, and teach `knot-bundled` to
embed package data files and skip `tsc -b` for code-free packages.

- **Model:** Gemini Carbon — cross-crate manifest schema, path-containment validation, preset derivation, and `build.rs` bundling changes.
- **Implementation context:**
  - Modify [`crates/knot-model/src/extensions/package.rs`](../../crates/knot-model/src/extensions/package.rs)
    (splitting a submodule under `extensions/package/` if helpful):
    - Change `Manifest.main` to `Option<String>`. Reject manifests where both
      `main` is `None` and `contributes` is empty, and reject `contract.is_some()`
      or `!entitlements.is_empty()` when `main` is `None`.
    - Add `Contributes` (`colors`, `icons`, `languages`, `themes`,
      `keymap_presets`) and resolved data on `InstalledPackage` (`ColorDefinition`s,
      `(String, IconDefinition)`s, `LanguageDefinition`s, `ThemeDefinition`s,
      `KeymapPresetSpec`s).
    - Resolve `.scm` paths (single string or non-empty `Vec<String>` joined with
      `"\n"`) and `.jsonc` theme/preset paths via `read_contained_file` for
      installed packages and an embedded `data: &BTreeMap<String, Arc<str>>` map
      for `bundled_package`, validating relative paths (`Component::Normal`, no
      `\`, non-empty segments) and reporting file-attributed errors.
  - Modify [`crates/knot-model/src/commands/keymaps/presets.rs`](../../crates/knot-model/src/commands/keymaps/presets.rs):
    - Add `KeymapPresetSpec` (`name`, `title`, `base: Option<String>`,
      `bindings`, `macos`, `windows`, `linux`) with `Deserialize`, validation
      (`base` only `"knot"`, non-empty name not `"knot"`, valid keystrokes after
      `secondary-` expansion, `command: null` allowed only when `base.is_some()`),
      and `resolve(&self, knot: &[PresetBinding], platform: Platform) -> KeymapPreset`
      mirroring `derive` in
      [`extensions/@knot/keymaps/src/preset.ts`](../../extensions/@knot/keymaps/src/preset.ts).
  - Modify [`crates/knot-bundled/src/lib.rs`](../../crates/knot-bundled/src/lib.rs),
    [`crates/knot-bundled/src/build.rs`](../../crates/knot-bundled/src/build.rs),
    and [`src/app/extensions/bundled.rs`](../../src/app/extensions/bundled.rs):
    - Add `pub data: &'static [(&'static str, &'static str)]` to `BundledSource`,
      collecting `.scm` and `.jsonc` files inside the package directory outside
      `knot.jsonc`, `tsconfig.json`, `assets/`, `src/`, `dist/`, and `test/`.
    - Fingerprint `knot.jsonc` and collected data files; include a package in
      the `tsc -b` wrapper solution only when `package.join("tsconfig.json").is_file()`,
      and run `tsc -b` only when at least one package in the crate has a
      `tsconfig.json`.
    - Adapt `graph_for_package` callers in
      [`src/app/extensions/host.rs`](../../src/app/extensions/host.rs) to read
      `package.manifest.main.as_deref()` so the workspace compiles cleanly
      before Checkpoint 2 wires native contribution commit.
- **Validation:** Unit tests in `knot-model` (`extensions::package::tests` for
  optional `main`, `contract`/`entitlements` rejection without `main`, path
  traversal/symlink rejection on `.scm`/`.jsonc` files, multi-file `.scm`
  concatenation, invalid theme/color/icon/preset diagnostics; `commands::keymaps::tests`
  for `"base": "knot"` per-platform resolution and `secondary-` expansion) and
  `knot-bundled` (`build::tests` for code-free packages skipping `tsc` and
  embedding data files); `just check`.
- **Review gate:** Review the `knot.jsonc` `contributes` and `KeymapPresetSpec`
  shapes before wiring foreground registration.

### 2. Foreground native registration, rollback, and restart for declarative packages

Register admitted packages' declarative contributions natively on the
foreground in dependency order, skip V8 isolate creation for code-free
packages, and support atomic rollback and `Developer: Restart Extension…`.

- **Model:** Gemini Carbon — foreground lifecycle ownership, background query compilation, rollback, and restart flows in `ProductExtensionHost`.
- **Implementation context:**
  - Modify [`src/app/extensions/host.rs`](../../src/app/extensions/host.rs):
    - Pre-compile declarative `LanguageDefinition`s of enabled, granted
      packages in parallel on `cx.background_executor()` before stepping
      `DependencyPlan`.
    - In startup admission and `restart_package`, allocate `ExtensionKey` and
      call `admit_package(key, package)` for code-free and `main` packages
      alike. Commit declarative contributions on the foreground under `key` in
      order: `ApplicationThemes::define_color`, `ApplicationIcons` (`glyph_exists`
      check + `define`), `ApplicationLanguages` (`check_language_defaults` +
      `register`), `ApplicationThemes::register`, and
      `ApplicationKeymapPresets::register` (resolving each `KeymapPresetSpec`
      against the platform's native Knot preset, and calling
      `keymaps::apply_at_startup`-compatible re-selection on restart when
      needed).
    - When `package.manifest.main` is `None`, skip `graph_for_package`,
      `package_owner` storage binding, and `load_package` (no `ExtensionPool`
      capsule is created); return an immediate ready `StartupAttempt` (or roll
      back via `remove_lifecycle(key, cx)` if compilation or foreground
      validation failed).
    - When `package.manifest.main` is `Some`, run `load_package` after
      committing declarative contributions; if `load_package` or `main`
      evaluation fails, the existing `StartupAttempt` rollback calls
      `pool.unload(key)` and `remove_lifecycle(key, cx)`, tearing down both
      declarative and imperative registrations together.
    - Guard `pool.unload(key)` on unload/restart/entitlement toggle so unloading
      a code-free `key` (not present in `self.lifecycles` / `pool`) cleanly
      removes only its foreground registrations and `package_keys` entry.
- **Validation:** Headless product tests in
  [`src/app/product/tests/startup.rs`](../../src/app/product/tests/startup.rs)
  and
  [`src/app/product/tests/extension_restart.rs`](../../src/app/product/tests/extension_restart.rs)
  covering: a code-free installed package registering languages, icons, colors,
  themes, and derived presets with zero entries in `memory_report`; a hybrid
  (`contributes` + `main`) package; `post-init.js` overriding declarative
  registrations; atomic rollback and dependent failure when a declarative
  contribution fails foreground checks (duplicate color/icon, unknown Lucide
  glyph, undefined setting in language defaults, bad tree-sitter query); and
  `Developer: Restart Extension…` live-reloading edited `.scm` / `.jsonc` files
  of an installed code-free package; `just check`.
- **Review gate:** Run `Developer: Show Extension Startup Report` and
  `Developer: Show Extension Memory` in the built app.

### 3. Migrate the 24 bundled `language-*` packages to declarative manifests and `.scm` files

Convert the 23 pure `@knot/language-*` packages to code-free packages with real
`.scm` query files, move `@knot/language-markdown`'s static definitions into
`knot.jsonc`, and move static language/query validation tests from the fake JS
host into `knot-ext-languages`.

- **Model:** Gemini Helium — mechanical conversion of 24 uniform language packages, guarded by the existing `knot-ext-languages` editing and highlighting test suites.
- **Implementation context:**
  - Under [`extensions/@knot/language-*`](../../extensions/@knot):
    - For the 23 pure `language-*` packages (`c`, `cpp`, `css`, `dockerfile`,
      `go`, `html`, `ini`, `java`, `json`, `just`, `kotlin`, `lua`, `make`,
      `python`, `ruby`, `rust`, `shellscript`, `sql`, `swift`, `toml`,
      `typescript`, `xml`, `yaml`): write `queries/*.scm` from
      `src/queries/*.ts` (preserving query comments and using multi-file `.scm`
      arrays in `language-typescript` for shared `ecma` and `jsx` queries), move
      `LANGUAGES` (including `settings` defaults in `go`, `html`, `json`, `make`,
      `ruby`, `yaml`) and `FILE_ICONS` (`contributes.colors` for `icon.<id>` and
      `contributes.icons` for `file.<id>`) into `knot.jsonc`, omit `main`, and
      delete `src/`, `tsconfig.json`, and `test/languages.test.ts` (retaining
      `test/cases/` and `test/fixtures/`).
    - In [`extensions/@knot/language-markdown`](../../extensions/@knot/language-markdown):
      move `markdown` (adding `"settings": { "editor.softWrap": true }` in place
      of `settings.set` in `extension.ts`), `markdown_inline`, `icon.markdown`,
      `file.markdown`, and `markdown.preview` into `knot.jsonc` and
      `queries/*.scm`; delete `src/languages.ts`, `src/queries/`, and
      `test/languages.test.ts`, keeping `main` for `pasteContract` and
      `startPreviews` (`src/paste.ts`, `src/preview.ts`, `test/preview.test.ts`).
  - In [`crates/knot-ext-languages/tests/languages/`](../../crates/knot-ext-languages/tests/languages/main.rs):
    - Port the static assertions from
      [`scripts/extensions/testing/languages.ts`](../../scripts/extensions/testing/languages.ts)
      and `languages.test.ts` (comment/bracket token hygiene, unique bracket
      openers, `file.<id>` icon resolution, capture-name and predicate allowlists
      across highlights/injections/indents/folds, full compiled-in grammar
      coverage, `#set! injection.language` target coverage, and unique
      `fileNames`/`fileExtensions`/`interpreters` claims across bundled
      languages, plus asserting `memory_report` lists only `@knot/language-markdown`
      among `knot_ext_languages::PACKAGES`).
    - Delete `scripts/extensions/testing/languages.ts`,
      `scripts/extensions/testing/languages.test.ts`, and the
      `"knot/testing/languages"` path entry in
      [`scripts/extensions/tsconfig.test.json`](../../scripts/extensions/tsconfig.test.json).
- **Validation:** `cargo nextest run -p knot-ext-languages -p knot-app` and
  `just check`.
- **Review gate:** Open `.rs`, `.tsx`, and `.md` files in the running app;
  check syntax highlighting, indentation/comments, Explorer and tab file icons,
  `Markdown: Open Preview`, and `Developer: Show Extension Memory` (verifying
  the 23 pure `language-*` packages have no V8 isolates).

### 4. Migrate `@knot/themes` and `@knot/keymaps` static definitions to `.jsonc` files

Move the 10 bundled themes and 2 derived keymap presets (`vscode`, `intellij`)
out of TypeScript into declarative `.jsonc` files, keeping their `main` modules
solely for selection commands and pre-[D290](../roadmap.md) storage restoration.

- **Model:** Gemini Helium — focused data extraction for two packages with clear parity checks in `knot-ext-workbench`.
- **Implementation context:**
  - In [`extensions/@knot/themes`](../../extensions/@knot/themes):
    - Convert `src/themes/*.ts` into `themes/*.jsonc` (10 theme files) listed
      under `contributes.themes` in `knot.jsonc`; remove `themes.register` loop,
      `src/themes/`, and `src/themes.ts` from `src/extension.ts`, keeping
      `restore()`, `restorePack()`, `themes.select`, and `themes.selectIconPack`.
    - Port the static theme assertions from `test/themes.test.ts` (all 10 themes
      registered with appearances, complete native color keys, valid captures and
      hex colors, complete chrome keys, Islands defaults) to
      [`crates/knot-ext-workbench/tests/workbench/themes.rs`](../../crates/knot-ext-workbench/tests/workbench/themes.rs),
      and delete `test/themes.test.ts` (keeping `selection.test.ts` and
      `icon-pack.test.ts`).
  - In [`extensions/@knot/keymaps`](../../extensions/@knot/keymaps):
    - Convert `src/vscode.ts` and `src/intellij.ts` into `presets/vscode.jsonc`
      and `presets/intellij.jsonc` (`"base": "knot"`) listed under
      `contributes.keymapPresets` in `knot.jsonc`; remove preset derivation and
      registration (`src/preset.ts`, `src/vscode.ts`, `src/intellij.ts`) from
      `src/extension.ts`, keeping `restore()` and `keymaps.select-preset`.
    - Port the per-platform `vscode` and `intellij` binding parity assertions
      from `test/vscode.test.ts` and `test/intellij.test.ts` into Rust tests
      ([`crates/knot-ext-workbench/tests/workbench/keymaps.rs`](../../crates/knot-ext-workbench/tests/workbench/keymaps.rs)
      or `knot-model` preset tests), keeping the picker and storage-record tests
      in `extensions/@knot/keymaps/test/`.
- **Validation:** `cargo nextest run -p knot-ext-workbench -p knot-model` and
  `just check`.
- **Review gate:** Run `Select Theme…` and `Select Keymap Preset…` (switching
  between Knot, VS Code, and IntelliJ presets) in the running app.

### 5. Update manifest schema, documentation, and cold-start measurements

Update `knot.schema.json`, extension guides, architecture and decision
documents, and the startup performance report, then close the plan.

- **Model:** Gemini Carbon — cross-document ownership check against `review-docs` rules and release cold-start measurements.
- **Implementation context:**
  - Read [`.agents/skills/review-docs/SKILL.md`](../../.agents/skills/review-docs/SKILL.md)
    and [`docs/README.md`](../README.md) before editing docs.
  - Update [`docs/schemas/knot.schema.json`](../schemas/knot.schema.json) for
    optional `main` (`anyOf` requiring `main` or `contributes`, forbidding
    `contract`/`entitlements` without `main`) and `contributes` (`colors`,
    `icons`, `languages`, `themes`, `keymapPresets`).
  - Update [`docs/extension-api/packages.md`](../extension-api/packages.md),
    [`languages-and-themes.md`](../extension-api/languages-and-themes.md), and
    [`commands-and-keys.md`](../extension-api/commands-and-keys.md) to document
    declarative `contributes`, `.scm` query arrays, `"base": "knot"` preset
    files, and code-free packages alongside the imperative APIs.
  - Update [`docs/development.md`](../development.md) (`knot-bundled` data-file
    embedding and code-free `language-*` layout) and the architecture references:
    [`extension-host.md`](../architecture/extension-host.md),
    [`editor-and-languages.md`](../architecture/editor-and-languages.md),
    [`semantic-ui.md`](../architecture/semantic-ui.md), and
    [`commands.md`](../architecture/commands.md).
  - Record the validated rationale in
    [`docs/decisions/extension-host.md`](../decisions/extension-host.md),
    [`docs/decisions/semantic-ui.md`](../decisions/semantic-ui.md),
    [`docs/decisions/commands-and-settings.md`](../decisions/commands-and-settings.md),
    and [`docs/decisions.md`](../decisions.md) (declarative static contributions
    and code-free packages vs imperative-only startup isolates, `.scm` array
    concatenation vs build-time TS extraction, `"base": "knot"` preset patches,
    and why declarative views were excluded).
  - Re-measure release cold start (`KNOT_PERF_QUIT=1` and
    `scripts/perf-open.swift` where permissions allow) and resident memory, and
    update [`docs/reports/performance.md`](../reports/performance.md).
  - Upon approval, remove `docs/plans/d314-declarative-manifest-contributions.md`
    and D314 from [`docs/roadmap.md`](../roadmap.md) in the final plan-removal
    commit with the `Release-note:` trailer.
- **Validation:** `just check`.
- **Review gate:** Review `knot.schema.json`, the architecture/decision entries,
  and the updated cold-start measurements in `docs/reports/performance.md`.
