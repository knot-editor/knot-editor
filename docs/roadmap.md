# Roadmap

Everything Knot has not built yet: known bugs, architectural work and technical
debt, and features. Completed work lives in the
[architecture](architecture.md) references and [decisions](decisions.md).

Every item has the same shape:

- **Title** with its stable `D###` identifier, or `B###` for bugs. IDs are
  never renumbered or reused; a new item takes the next unused ID.
- **Depends on** lists the unfinished items that must be complete, or designed
  together with this one, before it. Finished items are not listed.
- **Description** says what is missing today and when it becomes worth doing,
  then what to build.

The next unused ID is **D328**, and for bugs **B011**; take it for a new item and bump this line.

Each section is ordered so that an item comes after the items it depends on,
wherever the sections allow it. Items with no dependencies are ordered by
priority. [Next up](#next-up) orders the work to do next across all sections;
an item there is worth doing in that order, whatever its own trigger says. An
item marked 🚧 has a plan under [plans/](plans/).

Knot has no users, so every current command, binding, setting, surface, API,
and stored format may be redesigned or removed, with no migration or
compatibility path. Descriptions name current behavior only as a starting
point.

## Next up

- D320 — Decouple `knot-host` from downstream `knot` handlers and clean up root crate dependencies.
- D322 — Cut test compile/link fan-out and fix test determinism and soundness.
- D327 — Deduplicate SQLite setup, Picker DTOs, handler boilerplate, and shared TS utilities.
- D323 — Replace invasive `test-support` and `cfg(test)` forks with dependency injection.
- B008 — Extension isolate races and leaked promises on cancellation and keybinding batch failure.
- B009 — Extension unload blocks the UI thread on V8 teardown.
- B010 — Unbounded JS handle maps in extension bootstrap leak memory.
- D324 — Rebalance tests down the pyramid and expand platform coverage.
- D318 — Eliminate redundant JSON encoding across the extension ↔ native bridge.
- D319 — Fully type the TypeScript host bridge and generate shared native tables.
- D325 — Move UI-independent policy and Unix process helpers out of `src/app`.
- D326 — Split `knot-protocol/src/lib.rs` and the marathon `paint`/`render` functions.
- D252 — Rethink how document events reach their consumers

- D006 — File drag and drop. 🚧
- D205 — Drag tree rows to other apps
- D177 — Multi-select in trees.
- D266 — Spell checking.
- D305 — Commit actions in the log.
- D149 — Line ending facts and conversion.
- D255 — Context lines in search results.
- D201 — Preview replacement results.
- D288 — Blame an older revision.
- D232 — Multi-file diff view.
- D302 — Detected tasks.
- D301 — Problem matchers and next-error navigation.
- D208 — Vim pane swap and rotate.
- D277 — Vim `ctrl-w n`.
- D293 — Push approval dialog.
- D196 — Images in terminals.
- D308 — Find in terminal.
- D016 — Sandboxed workspace roots.
- D012 — Persistent undo and history trees.
- D224 — Improve entitlement management window.
- D115 — Lifecycle hooks and native command overrides.
- D200 — Progress reporting.
- D290 — Persisted user settings.
- D166 — Guided personal configuration.
- D317 — Lazy package activation.

Remove an item from this list when it is done or dropped.

## Working an item

Before implementing an item, draft its plan with the `/brainstorm-plan` skill:
it analyzes the item in its own session and writes the design in
`docs/plans/d###-<slug>.md`, however small the item is. Mark the item 🚧
with a link to the plan, and keep design detail out of this file. Remove the
item once its durable behavior lives in the architecture references and
decisions, and remove its plan with it. Reports under [reports/](reports/)
hold the analyses that support some items.

## Bugs

- **B008 — Extension isolate races and leaked promises on cancellation and keybinding batch failure**
  - Depends on: none
  - Description: Three turn-lifecycle bugs live in
    `crates/knot-host/src/engine/capsule.rs`: `reject_pending_for_root` removes
    `PendingRequest` entries without checking `response_queued`, so an
    already-queued `HostResponse` triggers `TurnOutcome::Fatal` and kills the
    isolate; keybinding batch failure calls `deferred_responses.clear()` without
    cleaning up their `pending` entries, hanging unrelated promises and leaking
    V8 resolvers; and `cancel_provider_turn` skips `settle_turn`, leaving
    abort-listener rejections in `local_state.rejections`. Fix all three and
    cover them with targeted `knot-host` tests
    ([report](reports/architecture-review.md#state-machine-bugs-and-foreground-blocking)).

- **B009 — Extension unload blocks the UI thread on V8 teardown**
  - Depends on: none
  - Description: `ProductExtensionHost::unload_lifecycle` and `on_release` call
    `RuntimePool::unload` on the gpui foreground thread, which runs
    `capsule.dispose_with_error` synchronously—blocking on `capsule.data.lock()`
    until any active worker exits V8, then running a microtask checkpoint and
    dropping the isolate on the UI thread. Mark the lifecycle stopping and call
    `terminate_execution()` synchronously on the foreground thread, then move
    isolate disposal and drop onto a background or worker thread
    ([report](reports/architecture-review.md#state-machine-bugs-and-foreground-blocking)).

- **B010 — Unbounded JS handle maps in extension bootstrap leak memory**
  - Depends on: none
  - Description: `buffers` (`crates/knot-host/src/js/bootstrap/buffers.ts`) and
    `windowTargets`/`panesByKey`/`presentationsByKey`/`viewNodesByKey`
    (`bootstrap/targets.ts`) strongly retain every buffer, window, pane, tab,
    and view wrapper ever seen in an isolate, pinning closed handles and their
    `WeakMap` metadata for the isolate's lifetime. Evict entries on
    close/dispose or hold them weakly via `WeakRef` and `FinalizationRegistry`
    ([report](reports/architecture-review.md#type-safety-coupling-and-resource-bounds)).

- **B005 — A modal attaches to the main window, not its own**
  - Depends on: none
  - Description: gpui sheets a dialog on the main window (the active window
    on Windows, the focused one on Linux), so Knot opens a modal only on the
    main window and `workbench.openModal` on a background window rejects;
    while Knot is not the active app a dialog opens as a plain window. Fix it
    in gpui with a `WindowOptions::parent` (plan:
    `../gpui-dialog-parent.md`, outside this repository); once released,
    pass the modal's window and drop the main-window check in
    `src/app/product/modal.rs`.

## Architecture and technical debt

- **D318 — Eliminate redundant JSON encoding across the extension ↔ native bridge**
  - Depends on: none
  - Description: Outbound host responses, `callContract`, and surface callbacks
    re-encode JSON multiple times: `declared_response_to_v8` calls `encode_json`
    a second time on an already-validated `EncodedValue::Json` and parses it
    back from JSON text; `callContract` performs six JSON serialize/parse passes
    per reply; and `encodeAnswer` decodes V8 to a typed Rust struct, serializes
    it to JSON for JS, and immediately deserializes it back in `show_picker`.
    Remove the duplicate `encode_json` pass (or serialize directly to V8
    values), pass contract replies without double-escaping, stash decoded
    surface answers on `ActiveCompletion` like `answerTree` does, and replace
    the 62 manual `impl HostSuccess` blocks with a derive or blanket impl
    ([report](reports/architecture-review.md#multi-pass-json-encoding)).

- **D319 — Fully type the TypeScript host bridge and generate shared native tables**
  - Depends on: none
  - Description: `operations.d.ts` omits the 14 zero-argument operations and
    all return types, so `request()` in
    `crates/knot-host/src/js/bootstrap/requests.ts` accepts any string for
    zero-arg ops and returns `Promise<Native>` (`any`). Separately,
    `scripts/extensions/testing/host/native.ts` has already drifted from
    `knot-model` (9 vs 83 native icons; 42 vs 55 native settings), while five
    brittle `include_str!` string-splitting tests guard the rest. Emit all
    operation names and return types into `operations.d.ts`, constrain
    `request()` to declared operations, and generate `native.ts` (and shared
    native tables) from Rust instead of hand-mirroring and string-splitting
    ([report](reports/architecture-review.md#type-safety-coupling-and-resource-bounds)).

- **D320 — Decouple `knot-host` from downstream `knot` handlers and clean up root crate dependencies**
  - Depends on: none
  - Description: `knot-host` relies on `inventory`-registered operations
    defined only in downstream `knot` (hardcoding
    `registry().get("mutateKeybindings").expect(...)` in `capsule.rs`), which
    forces 5.2k LOC of engine tests (`src/app/extensions/host/engine_tests.rs`)
    into `knot`, leaks `v8` into root `Cargo.toml` `[dependencies]` for a
    single test, and requires exposing `knot-host` internals under
    `test-support`. Pass the operation registry and keybinding hook into
    `knot-host` explicitly so engine tests live in `knot-host`, remove `v8` and
    unused `unicode-width` from root `Cargo.toml`, gate test-only `tempfile`
    and `jsonc-parser` behind `test-support`, and drop `interprocess` once
    `knot-model` re-exports its listener type
    ([report](reports/architecture-review.md#type-safety-coupling-and-resource-bounds)).

- **D322 — Cut test compile/link fan-out and fix test determinism and soundness**
  - Depends on: none
  - Description: `cargo nextest` compiles and links 7 empty test binaries (6
    linking `knot` + `gpui` + `v8` in `knot-app` and `knot-ext-*`, plus
    `knot-grammars`) and leaves `knot-app/tests/` (3 heavy binaries) and
    `knot-terminal/tests/` (6 binaries) unconsolidated; `knot-ext-languages`
    runs ~1,200 cases across 8 topics in one serial fail-fast test; 109
    `add_window_view` calls still leak apps and PTYs; 10
    `unsafe { std::env::set_var }` calls are UB under multi-threaded
    `cargo test` (run by macOS/Windows CI); `compare.rs` and `search.rs`
    advance the fake clock inside `wait_until` loops (plus 62 raw
    `advance_clock` and 23 `thread::sleep` calls); `bundled_packages.rs`
    hardcodes 37 of 44 packages; and `isolate_git()`/`FakeRepository` helpers
    are duplicated across crates. Add `test = false` to empty targets,
    consolidate `knot-app` and `knot-terminal` integration binaries, split
    `knot-ext-languages` by topic, replace `env::set_var` with `Command::envs`,
    replace `add_window_view` and clock-polling/`sleep` loops, auto-discover
    bundled packages, and deduplicate test fixtures
    ([report](reports/architecture-review.md#2-tests-architecture)).

- **D323 — Replace invasive `test-support` and `cfg(test)` forks with dependency injection**
  - Depends on: D320
  - Description: 303 `#[cfg(...feature = "test-support"...)]` gates live in
    production code, and several silently alter real behavior:
    `src/app/extensions/host/storage.rs` swaps user SQLite for in-memory via
    `#[cfg]`, `knot-host` adds extra channels and per-request fault locks under
    `test-support`, and `#[cfg(test)]` stand-ins in `product/commands.rs` and
    `product/stripes.rs` make `knot` unit tests run different command/stripe
    paths than production and `knot-ext-*`. Meanwhile, `src/app/product/tests.rs`
    parallels `src/app/product/driver/`, and `benches/tree.rs` is gated on
    `test-support`. Inject storage and test stand-ins explicitly instead of
    mutating behavior under `#[cfg]`, unify `product/tests.rs` with `driver/`,
    decouple `benches/tree.rs`, and trim `test-support` hooks
    ([report](reports/architecture-review.md#invasive-test-support-coupling-and-behavioral-divergence)).

- **D324 — Rebalance tests down the pyramid and expand platform coverage**
  - Depends on: none
  - Description: Full-stack GPUI+V8 tests (1,734) nearly equal pure Rust unit
    tests (1,816): `src/app/product/tests/` uses 269 windowed vs 166 headless
    setups, several `knot-ext-vcs` files open native windows where 0–1 tests
    need one, and `knot-ext-vcs` alone grew to 251 GPUI+V8 tests (many checking
    picker, menu, and state logic suited for `@knot/vcs` and `@knot/git`
    `node:test` suites). Meanwhile, PR CI runs full tests only on Linux, the TS
    fake host hardcodes `platform: "macos"`, and `knot-webview` has no native
    attachment or IPC tests. Switch unnecessary windowed tests to headless,
    move pure extension state and picker tests down to `node:test`, add a
    `platform` setter in the TS fake host, and review macOS/Windows PR CI and
    `knot-webview` integration coverage
    ([report](reports/architecture-review.md#top-heavy-gpuiv8-layer-leaks-bottlenecks-and-duplication)).

- **D325 — Move UI-independent policy and Unix process helpers out of `src/app`**
  - Depends on: none
  - Description: Several non-UI state machines and validation rules live inside
    GPUI modules, forcing coverage up into heavy product tests (`view_layout.rs`
    has 2.8k LOC and 5 unit tests), and two Unix `unsafe` helpers live in
    `src/app`. Move composite, layout, and session validation and watch state
    machines out of `view_layout.rs`, `view_controls.rs`,
    `extensions/host/composites.rs`, `product/sessions.rs`, and
    `extensions/semantics.rs` into `knot-model` (keeping single-use handler arg
    structs beside their handlers), move the Unix helpers in
    `extensions/process.rs` and `terminal/process.rs` into `knot-process` and
    `knot-terminal` so `knot` drops `libc` and `unsafe`, and move
    `resource_title` URI decoding onto `knot_model::resource::ResourceUri`
    ([report](reports/architecture-review.md#inverted-thin-gpui-shell-invariant)).

- **D326 — Split `knot-protocol/src/lib.rs` and the marathon `paint`/`render` functions**
  - Depends on: none
  - Description: `crates/knot-protocol/src/lib.rs` holds 127 public types in
    one 2,048-line file, `src/app/editor/paint.rs::paint` is 1,127 lines, and
    `src/app/tree_view.rs::render` is 722 lines. Split `knot-protocol/src/lib.rs`
    into domain submodules (re-exported from the crate root) and break `paint`
    and `render` into focused phase helpers
    ([report](reports/architecture-review.md#god-files-overgrown-structs-and-marathon-functions)).

- **D327 — Deduplicate SQLite setup, Picker DTOs, handler boilerplate, and shared TS utilities**
  - Depends on: none
  - Description: Several copy-pasted layers have diverged or add unnecessary
    friction: `recovery.rs` and `extensions/storage.rs` duplicate SQLite
    opening, pragmas, and schema checks while `state_database.rs` omits
    `busy_timeout`, `synchronous`, and `journal_mode`, and all three use
    `std::sync::Mutex::lock().unwrap()` instead of `parking_lot::Mutex`;
    `PickerTab`, `PickerSection`, `PickerAction`, and `PickerToggle` are
    duplicated between `knot-protocol` and `knot-model`; handlers repeat
    `ExtensionKey::new` (63×) and `knot-protocol` repeats `u64` ID newtypes;
    `src/app/settings.rs` has 29 stringly-typed `.expect()` calls; and bundled
    TS packages duplicate `isGone` (7×, 4 error-code sets), URI helpers (6+×,
    with a `"file:///"` → `"file:"` bug), `utf8Length` (3×), and
    `rowId`/`parseRowId` (3×). Extract a shared SQLite opener with
    `parking_lot::Mutex`, deduplicate Picker DTOs and small handler/protocol
    boilerplate, tighten native setting lookups, and consolidate the shared TS
    utilities in `extensions/lib`
    ([report](reports/architecture-review.md#concrete-duplication-and-robustness-hotspots)).

- **D265 — Faster highlighting of a minified file**
  - Depends on: none
  - Description: The 5 MB single-line fixture from `cargo run --release -p knot-model --example perf_fixtures -- <dir>`
    shows its first frame at 0.87 s, but its highlighting reaches the screen
    only at 3.3 s, about 1.45 s after the `first parse done` milestone, and
    Knot holds 630–790 MB, against 2.2 s and 1.5 GB in Zed and 1.2 s for the
    10 MB file ([report](reports/performance.md#next-to-the-other-editors)).
    Profile the gap between parse and paint and where the memory goes, with
    `scripts/perf-open.swift` and samply, and fix what stands out.

- **D264 — Finish the performance measurements**
  - Depends on: none
  - Description: The [performance report](reports/performance.md) lacks
    scrolling and find in the large files, file-picker queries and Git status
    on the kernel, typing in the minified file, Sublime Text and VS Code with
    a small file or none, and a working day's session (memory and typing
    latency at its start and end, and what grows between). Measure them with
    `scripts/perf-open.swift` and `scripts/perf-latency.swift` (`page` for scrolling; type into
    the find bar or picker for queries) and rank what stands out.

- **D257 — Measure the global allocator on Linux**
  - Depends on: none
  - Description: Knot uses the system allocator. On macOS mimalloc showed no
    gain on the [benchmarks](reports/benchmarks.md#global-allocator), so it
    isn't adopted. glibc malloc fragments and holds memory on Linux, which a
    long-running editor with many buffers, isolates, and terminal frames could
    feel. Repeat the comparison on Linux, temporarily setting mimalloc as the
    `#[global_allocator]` in the benches, and measure resident memory after
    many open and close cycles. Adopt it in `knot-app` only if the gain is
    measurable. V8 and libghostty-vt allocate natively, so the Rust allocator
    doesn't affect them.

- **D252 — Rethink how document events reach their consumers**
  - Depends on: none
  - Description: The document collection observes each document's model once
    and calls recovery and autosave directly from that callback, while
    application observation is a separate signal and each consumer keeps its
    own per-document state and removal hook. Consumers are added by editing
    the collection, and the callback fires on every buffer notification, not
    only text commits. This is clumsy; find a design where a consumer
    declares what it needs (text commits, persistence, removal) in one place.

- **D279 — Strip the nightly binary and archive its dSYM**
  - Depends on: none
  - Description: The nightly `knot` binary is ~148 MiB, mostly V8, the
    tree-sitter grammars, and gpui linked statically; stripping saves ~36 MiB
    (line tables ~9 MiB, symbols ~27 MiB, measured Dec 2025) while leaving
    112 MiB behind. Do it once download size matters: strip the shipped
    binary and archive its dSYM with the nightly release so user backtraces
    stay symbolizable.

- **D316 — Coverage-guided fuzzing for terminal, host, and core**
  - Depends on: none
  - Description: Randomized tests use `proptest`, which is not coverage-guided,
    so multi-byte VT escape sequences in `knot-terminal`, module-graph and V8
    marshal corner cases in `knot-host`, and deep edit/anchor sequences in
    `knot-core` have no libFuzzer coverage. Add a standalone `fuzz/`
    `cargo-fuzz` workspace (kept out of the stable Cargo workspace) with
    targets for `knot-terminal` VT streams and `RenderState` reads, `knot-host`
    module-graph validation and boundary marshaling in a reused isolate, and
    `knot-core` buffer, transaction, and anchored-range operations, and run
    bounded fuzz sessions in a scheduled workflow.

- **D317 — Lazy package activation**
  - Depends on: none
  - Description: Packages with runtime JavaScript still boot a V8 isolate
    eagerly at launch even when nothing uses them yet (`@knot/find`,
    `@knot/search`, `@knot/diff`, `@knot/language-markdown`, and — once D290
    persists user settings — `@knot/themes` and `@knot/keymaps`). Extend
    `knot.jsonc` `contributes` with static `commands`, `keybindings`, `menus`,
    and `settings` definitions (registered natively before `post-init`, with
    JavaScript attaching command handlers when activated) and
    `activationEvents` (`onCommand`, `onContract`, `onLanguage:<id>`), so
    packages opting into `activationEvents` sleep at startup and boot their
    isolate only on the first matching command, contract `client()` call, or
    buffer language. Also compile a language's queries on its first use:
    startup waits about 0.95 s for all of them, 0.9 s of it for Swift's
    ([report](reports/performance.md#startup)).

- **D321 — Extract a lightweight launch crate for `knot-cli`**
  - Depends on: none
  - Description: `knot-cli` (190 LOC) only uses CLI argument parsing (`entry`)
    and the launch socket (`launch_socket`), yet depends on all of `knot-model`,
    pulling in `tree-sitter`, `knot-grammars`, `rusqlite`, `tokio`, and other
    editor dependencies. Split `entry` and `launch_socket` into a small
    `knot-launch` crate shared by `knot-cli` and `knot`, and add a
    socket-handoff integration test for `knot-cli`
    ([report](reports/architecture-review.md#crate-and-dependency-hygiene)).

## Features

### Workspace, projects, and files

- **D222 — HTTP client for extensions**
  - Depends on: none
  - Description: Extensions have no network access. Do it when a package needs
    one: a `fetch`-shaped HTTP client gated by the `network` entitlement, which
    exists for remote web view content.

- **D254 — Replace across files**
  - Depends on: none
  - Description: Cross-file search finds matches but cannot change them. Add
    a replacement to a search: preview the changes in the results tab, apply
    them to every matching file or to chosen ones as one undoable step per
    document, open documents included, with regex replacement templates as
    buffer find has them.

- **D255 — Context lines in search results**
  - Depends on: none
  - Description: A results tab shows only the matching lines. Show a few lines
    around each match, as Zed's excerpts do, with each file's syntax
    highlighting, and merge nearby matches into one excerpt.

- **D256 — Spike a preview pane in the search popup**
  - Depends on: none
  - Description: The Find in Files popup lists matching lines with no
    surrounding code. Prototype a pane beside or under its rows that shows the
    highlighted match in its file, as JetBrains' Find in Files does, and
    decide whether it reads well in Knot's popup before building it properly.

- **D166 — Guided personal configuration**
  - Depends on: none
  - Description: A new user gets no hint that Knot is customized through
    personal config and extensions. Do it before Knot is offered to other
    users: on first launch, create an `AGENTS.md` in the user config folder
    that tells coding agents how to customize Knot, and present that folder as
    a special built-in project so it is one click away.

- **D205 — Drag tree rows to other apps**
  - Depends on: none
  - Description: Tree rows drag only within Knot and the editor. Finder, mail clients, and
    other apps take nothing from them. Do it when daily use wants to hand an
    explorer file to another app: start a native OS drag carrying the row's
    `resource` as a file when the pointer leaves the window, and decide
    whether that drag copies or moves.

- **D177 — Multi-select in trees**
  - Depends on: none
  - Description: Contributed trees select one row, so explorer actions apply to
    one item. Do it when daily use wants bulk delete, copy, or move: let trees
    select several rows, return them from the selected-item API, and apply
    explorer actions to all of them.

- **D006 — File drag and drop** 🚧
  - Depends on: none
  - Description: Knot ignores files dragged in from Finder and other apps. Let
    the editor area, terminals, and the explorer take them. See the
    [plan](plans/d006-file-drag-and-drop.md).

### Extension platform and language tooling

- **D290 — Persisted user settings**
  - Depends on: none
  - Description: Settings live in memory and are rebuilt from config code on
    every launch, so a choice made through a menu or command, such as the
    explorer's Auto-Reveal, Compact Folders, and Show Ignored toggles, is lost
    at restart, and packages can only keep it by storing it themselves. Add a
    user settings store that such writes reach and that loads before packages
    start, with a defined precedence against values set by config code, and
    drop the per-package `storage` `selection` / `iconPack` shims in
    `@knot/themes` (`theme.mode`, `theme.dark`, `theme.light`, `icons.pack`)
    and `@knot/keymaps` (`keymap.preset`) so neither package needs to run at
    startup just to restore those choices. Also decide whether project
    `.knot/settings.json` files and this store share one format and mechanism.

- **D268 — Quit callback for packages**
  - Depends on: none
  - Description: Quit stops storage admission synchronously and runs no
    JavaScript afterwards, so a package cannot write state or clean up as Knot
    quits: the Bookmarks package loses up to two seconds of position changes
    in documents with unsaved edits, and a package that started a language
    server cannot ask it to exit gracefully. Add a bounded quit phase before
    storage stops, with an extension API such as `application.onWillQuit`
    whose handlers may write storage and run for a short, fixed time, then
    use it in `@knot/bookmarks` to flush its record.

- **D242 — Shared libraries between packages**
  - Depends on: none
  - Description: Bundled packages share code by compiling shared source from
    `extensions/lib` into each one, and third parties have only their own
    bundlers. Build real shared libraries as soon as packages really need them:
    a library module that consumers import by package name, evaluated in their
    isolate, with emitted declarations instead of hand-restated types.

- **D200 — Progress reporting**
  - Depends on: none
  - Description: A long-running task has no non-blocking way to show progress.
    Scanning the workspace file index takes about ten seconds on a very large
    project, and language-server indexing (D067) will too. Add a progress handle
    with a title, optional percentage, and cancellation, presented alongside
    notifications, with the file index scan as its first consumer.
    Deliver cancellation through the handle to the task that holds it.

- **D115 — Lifecycle hooks and native command overrides**
  - Depends on: none
  - Description: Extensions observe document and window changes after they
    commit. They cannot run before save, wrap or replace a native command, or
    react to a language change in time to affect it. Do it when format on save,
    an LSP client (D067), or a workflow that needs to customize a native
    command is selected, and before format on save in D067: add awaited hooks
    at a few named points (before save first) and a way to wrap a native
    command, with a bounded wait so a slow hook cannot block saving. The save
    pipeline it hooks into exists.

- **D067 — Language servers and semantic tokens**
  - Depends on: D200, D115
  - Description: No language client exists. The syntax highlighting work
    prepared for one: LSP language IDs, `Send` text snapshots, a highlight
    vocabulary that semantic token types and modifiers map onto, and a
    semantic-token paint layer above syntax. Do it when daily editing needs
    diagnostics, navigation, hover, or semantic highlighting: decide whether
    the client is native or an extension (if an extension that spawns servers,
    it needs the `process` entitlement), define a whole-range semantic-token contribution that
    scales to file-sized token counts unlike per-item anchored contributions,
    and connect diagnostics to decorations. Completion arrives over the existing
    `completion` contract. Inlay hints and
    diagnostic text use virtual text, hover uses editor popovers, and format
    on save builds on D115. Decide whether word candidates become a
    fallback group used only when language providers return nothing, as in VS
    Code and Zed; map LSP's `InsertReplaceEdit` onto the Enter and Tab ranges;
    and add commit characters, documentation panels, snippets, and richer
    edits to the completion contract. AI inline suggestions are a separate item
    (D239).

- **D239 — Inline suggestions (AI)**
  - Depends on: none
  - Description: The `completion` contract answers once per request, so slow
    or streamed suggestions need a separate Knot-defined contract. A provider
    would stream multi-line results, cancel as the user types, and show them
    as virtual text, accepted with their own keys rather than the
    list's. Do it when an AI provider is wanted: decide the streaming shape,
    how an accepted suggestion records for undo, and how it coexists with the
    completion list.

- **D300 — VS Code tasks files**
  - Depends on: none
  - Description: Repositories commonly commit `.vscode/tasks.json`, which Knot
    ignores. Do it when such projects are worked on in Knot: read the file in
    trusted folders and translate its basic fields (label, command, args, cwd,
    env, common variables) into tasks, dropping what tasks cannot express, as
    Zed does.

- **D301 — Problem matchers and next-error navigation**
  - Depends on: none
  - Description: Task output locations are clickable in the terminal, but
    nothing collects them, so there is no next and previous error. Do it when
    stepping through build errors becomes friction: decide how a task declares
    its output format, where matched locations are kept, and the navigation
    commands, as Emacs `next-error` and VS Code problem matchers do.

- **D302 — Detected tasks**
  - Depends on: none
  - Description: Every task must be written by hand. Do it when common
    project scripts are tedious to define: offer tasks from `package.json`
    scripts, justfile recipes, and Cargo targets through providers.

- **D027 — Interactive generated text views**
  - Depends on: none
  - Description: A package's read-only buffer shown in a composite is a
    generated view whose lines run commands on Enter or a click
    ([generated text](architecture/semantic-ui.md#generated-text)). The
    magit-style parts remain: actions on ranges finer than a line and several
    per line (stage a hunk, expand a section), sections that fold and expand
    in place, and keys other than Enter bound to the line under the caret. Do
    it when a concrete workflow such as a Git status view needs them.

- **D297 — Imperative updates of layout controls**
  - Depends on: none
  - Description: A layout holds controls rows that cannot be keyed, so
    toggling a checkbox or relabeling a dropdown means sending the whole layout
    again, which rebuilds the row. Do it when a modal or composite with
    frequently changing controls (the push dialog, a settings window) needs
    it: give controls items an optional `key` and a
    `control(key).update({ checked, label, disabled, options })` on the modal,
    composite, popover, and zone handles, which changes only those fields and
    keeps focus.

- **D273 — Web views on Wayland**
  - Depends on: none
  - Description: Web views are wry child views, which work on macOS
    and Windows but not on Wayland, where the member shows an error.
    gpui is not GTK, so WebKitGTK cannot be embedded in its windows. Do it
    when Wayland matters: run WebKitGTK offscreen in a helper process and paint
    its frames in gpui from shared memory, as Zeron's fallback path does,
    behind the same web view interface. WPE WebKit with dma-buf frames is the
    faster upgrade once distributions ship WPE 2.50 or later.

- **D296 — Keep covered web pages live**
  - Depends on: none
  - Description: An overlay over a web page replaces the whole page with a
    snapshot until it closes, so a toast that stays up stops the page from
    scrolling or taking clicks. Cut each overlay's bounds out of the live page
    instead (a window region on Windows, a layer mask on macOS, a shape region
    on X11), so the rest of the page stays live, and drop the snapshots. An
    overlay's shadow and rounded corners would clip to its rectangle. The
    window messages that show and resize calls deliver during a frame on
    Windows, which drop input, belong here too.

- **D298 — Larger heaps for packages that need them**
  - Depends on: none
  - Description: Every package's isolate heap is capped at 128 MiB, so a
    package holding large data, such as an index or a big result set, dies at
    the cap. Decide how a package gets a larger cap, up to about 1 GiB: a
    manifest field, an entitlement, or a higher default for all, and whether
    the user sees or approves it.

- **D019 — Quotas, backpressure, slow-consumer policy, and timeouts**
  - Depends on: none
  - Description: Correct policy depends on observed extension workloads. Do it
    with or before D067, whose language servers are the first workload that
    can affect responsiveness or resource use.

- **D065 — Runtime grammar loading**
  - Depends on: none
  - Description: A fixed tree-sitter grammar set is compiled into the binary;
    languages register by native grammar name, so an installed package cannot
    add a grammar Knot does not ship. Do it when a user needs a language
    outside the bundled set: load WASM grammars on the V8 that already hosts
    extensions, and let a registration ship its grammar. Tree-sitter's own wasm
    store is built on wasmtime, which would add a second engine, and native
    grammar libraries are ruled out, so this needs a Knot-owned store backend
    over V8's WASM API: it provides the grammar's lex functions and external
    scanner, which the native parser calls on every lex step, so start with a
    spike that measures per-token call overhead and isolate ownership on
    background parse threads. SQL, whose bundled grammar costs 13.5 MB of the
    binary, is the first grammar to move. C and C++, no longer bundled, return as the
    example third-party language package.

### Version control

These build on [version control](architecture/version-control.md).

- **D288 — Blame an older revision**
  - Depends on: none
  - Description: Blame shows only HEAD. Blame a file at another commit, and
    step to the blame before the commit that last changed a line, as
    IntelliJ's "Annotate Previous Revision" and GitLens do.

- **D305 — Commit actions in the log**
  - Depends on: none
  - Description: The log only shows history. Do it when acting on a commit
    from the log beats a terminal: check out, create a branch or tag at,
    cherry-pick, revert, and reset to the selected commit, as actions the
    backend supplies.

- **D293 — Push approval dialog**
  - Depends on: none
  - Description: Push writes the outgoing commits to the output as it runs,
    so the user cannot decide on them first. Before pushing, show the commits
    that would be sent and their changed files in a modal, as IntelliJ's push
    dialog does, with Push and Cancel; the output keeps the stat once the user
    approves.

- **D219 — Merge conflict resolution**
  - Depends on: none
  - Description: Conflicted files show only their markers. List conflicted files, accept ours,
    theirs, or both per conflict from the editor, and a three-way merge view
    built on composite views.

- **D232 — Multi-file diff view**
  - Depends on: none
  - Description: Changes can only be read one file per tab. Do it when
    reviewing a set of changes file by file becomes the bottleneck, as before
    committing or in a commit's details: one scrollable tab showing
    the diffs of all changed files, each collapsible, with navigation between
    files and hunks, as Zed's project diff and VS Code's multi-diff editor do.

- **D248 — Stage selected lines**
  - Depends on: none
  - Description: Stage Hunk and Unstage Hunk act on a whole hunk, so splitting
    one hunk across commits means editing the file. Do it when that comes up in
    daily committing: stage or unstage only the lines the selection covers, from
    the editor and from a file's diff, as JetBrains and VS Code do.

- **D249 — Staged changes only**
  - Depends on: none
  - Description: A file's diff compares the working copy with the last commit
    or the staged text; nothing shows the last commit against the staged text
    alone. Do it when reviewing exactly what a commit will contain needs more
    than dimmed staged hunks: a third base, both sides read-only.

- **D280 — Commit to several repositories at once**
  - Depends on: none
  - Description: The commit panel commits one repository. Do it if a change
    spanning repositories becomes common: one message committed to every
    repository with staged changes, with per-file inclusion, as JetBrains'
    commit dialog does.

### Package manager

- **D101 — Package manager** 🚧
  - Depends on: none
  - Description: Extension installation becomes an inspectable
    application-owned lifecycle: a lockfile, local archives, installs from git
    links, version-constrained dependencies, a manager surface, and updates
    with pinning and rollback. Git links replace a package registry, so
    publishing is a push and discoverability is a website; consent stays with
    entitlement grants. It promotes D033 and covers D101–D106; the
    [plan](plans/package-manager.md) holds the design and phases. Left for
    later, each when installs outgrow "trust this link": signing and verified
    publishers (D107), a hosted registry with in-editor search (D108), and
    private repositories, SSH or token credentials, and per-project package
    sets (D116).

### Editing and languages

- **D282 — Zed and Sublime keymap presets**
  - Depends on: none
  - Description: Add Zed and Sublime Text presets to `@knot/keymaps` once
    someone asks for them, derived from the Knot preset like the VS Code and
    IntelliJ ones.

- **D243 — Git languages and Knot as the git editor**
  - Depends on: none
  - Description: Git's own files open as plain text, and Knot can't be
    `GIT_EDITOR` because the launcher doesn't wait for the file to close.
    Register `gitcommit` (`COMMIT_EDITMSG`, `MERGE_MSG`, `TAG_EDITMSG`),
    `git_rebase` (`git-rebase-todo`), `git_config` (`.gitconfig`,
    `.gitmodules`), `gitignore` (`.gitignore`), `gitattributes`, and `diff`
    (`diff`, `patch`) with nvim-treesitter queries and editing data, and add
    `knot --wait`, which returns once the opened tabs close. Detection matches
    base names, so `.git/config` and `.git/info/exclude` need a path claim or
    stay unclaimed. Not every grammar has a crate that links against our
    tree-sitter; start by choosing a source per grammar, vendoring generated
    parsers into a Knot grammar crate where needed.

- **D131 — Richer language editing data**
  - Depends on: none
  - Description: Language editing configuration carries comment tokens, one
    block comment style, and bracket pairs. Comment continuation on Enter
    (`///`, `*` inside a block comment) and VS Code's `onEnterRules` are not
    modelled. Do it when writing doc comments needs them: extend the same
    registration rather than adding a parallel one. XML and HTML have no tag
    auto-closing (inserting `</name>` after typing `>`) or linked renaming of
    the matching tag; both are native editing behavior over the syntax tree,
    not bracket data, to do when markup editing needs them.

- **D266 — Spell checking**
  - Depends on: none
  - Description: Knot has no spell checker. Do it when misspelled words in
    comments and prose become friction: check only the regions a language
    marks, with nvim-treesitter's `@spell` and `@nospell` captures as the
    model (comments and prose strings checked; URLs and identifiers not),
    and decide where the dictionary comes from, how a word is added or
    ignored, and whether Markdown text and plain text files are checked in
    full. The bundled queries omit `@spell` today, so adding it is part of
    the item.

- **D135 — Reindent pasted text**
  - Depends on: none
  - Description: Lines are indented from the syntax tree on Enter, while typing
    a closer, and through Reindent Selected Lines and Reindent Buffer. Pasted
    lines keep the indentation they had where they were copied from. Do it when
    pasting code between different nesting depths needs a Reindent Selected
    Lines afterwards often enough to be friction: decide, as Zed's auto-indent
    on paste and VS Code's `editor.autoIndentOnPaste` do, whether to reindent
    every pasted line from the query or shift the block by the first line's
    change and keep its relative indentation, how pasting inside strings and
    comments behaves, and whether it needs a setting to turn it off.

- **D142 — Multiple and rectangular selections**
  - Depends on: none
  - Description: The editor handle and views hold one selection. Vim's
    visual-block mode, multi-cursor editing, and rectangular selection need
    several, and each edit across them is a bulk edit. Do it when visual-block
    mode or multi-cursor editing is selected: let views and the editor handle
    hold an ordered selection set, with rectangular selection as one way to
    create it, and apply edits across the set as one batch. Decide then whether
    `ctrl-v` in Vim's normal mode stays native paste or starts visual-block
    mode.

### Vim mode

The bundled Vim mode is built on generic editor primitives, so a Helix or
Kakoune mode could use them too. The
[extensibility report](reports/extensibility.md) lists the gaps that remain.

- **D277 — Vim `ctrl-w n`**
  - Depends on: none
  - Description: `ctrl-w n` does nothing in Vim mode, while Vim opens a new
    empty window. Do it when daily Vim use reaches for it: split the pane and
    open a new untitled document in the new half, as Zed's Vim mode and
    VSCodeVim's `:new` do.

- **D201 — Preview replacement results**
  - Depends on: none
  - Description: Vim's `:s` and Find's Replace change text without showing the
    result first; the user sees it only after the edit and undoes a wrong
    pattern. Missing: a live preview of what a replacement would produce while
    the pattern and replacement are typed, as Neovim's `inccommand` shows for
    `:s`, and the same for the Find bar's Replace. Do it when wrong
    substitutions cost daily editing time: compute the replaced text from
    `buffer.find` matches and the translated replacement, show it as
    decorations or a generated text surface without touching the buffer, and
    decide whether the preview needs a native expansion primitive so that it
    matches what `replace` would write. A candidate is a `replace` placement
    of virtual text that hides a range's text and shows the virtual
    text in its place, reflowing the line.

### Terminal

- **D039 — Shell integration**
  - Depends on: none
  - Description: Ordinary terminal input and output cover current shell
    workflows. Do it when daily use requires command boundaries or exit status:
    select supported shells and integration setup, and give the semantic
    prompts (OSC 133) that libghostty already parses a product contract.

- **D196 — Images in terminals**
  - Depends on: none
  - Description: Knot draws no inline images, because its libghostty-vt
    archives are built without the Kitty graphics protocol. Rebuild them from
    1.1.0 or later with every feature on, keep images off at runtime until
    they paint, then decode PNGs, paint the placements the render state lists
    below and above the text, and play animations. Decide how Knot identifies
    itself, since Claude Code shows image thumbnails only in terminals it
    recognizes, and which sources to accept besides inline data: reading any
    file path would let program output make Knot open local files.

- **D308 — Find in terminal**
  - Depends on: none
  - Description: A terminal's output cannot be searched. libghostty finds
    matches over the screen and scrollback, and keeps them valid as output
    arrives: put a find bar over it, with match highlights and next and
    previous match.

- **D309 — Clipboard writes from terminal programs**
  - Depends on: none
  - Description: Knot ignores OSC 52, so copying in a program on a remote
    machine, such as Vim over SSH, does not reach the local clipboard. Accept
    writes through libghostty's clipboard callback, and keep ignoring reads,
    which would let any program see what the user last copied.

### Platforms, accessibility, and website

- **D035 — macOS distribution**
  - Depends on: none
  - Description: Local `Knot.app` builds and the unsigned nightly cask cover
    dogfooding without release credentials. Do it when Knot is ready to run on
    other Macs: choose a release artifact, then add Developer ID signing,
    hardened runtime validation for V8, notarization, and an install/update
    path.

- **D238 — Crash and log capture for bug reports**
  - Depends on: none
  - Description: When Knot crashes or misbehaves on another machine, the user
    has nothing to attach to an issue. Do it before the public launch
    ([plan](plans/launch.md)): keep a rotating log file, record panics and
    crashes with a backtrace, and add a command that reveals them or opens a
    prefilled GitHub issue. Nothing is sent anywhere automatically.

- **D188 — Install the Windows launcher on PATH**
  - Depends on: none
  - Description: **Shell Command: Install 'knot' command in PATH** puts the
    folder of the running GUI editor on `PATH`, so `knot` in a shell starts the
    editor with no `--help`, errors, or exit codes. Do it before Knot is offered
    to Windows users: put the launcher's `bin` folder first on `PATH` instead
    (`src/app/shell_command/windows.rs`), with unit tests for the entry and its
    uninstall.

- **D189 — Windows installer**
  - Depends on: D188
  - Description: Windows ships only as a nightly zip that users unpack and put
    on the `PATH` with the palette install command. Do it when Knot
    is ready to run on other Windows machines: choose an installer format with
    a per-user install location, an "Add to PATH" option, file associations,
    and an update path.

- **D190 — Linux installer**
  - Depends on: none
  - Description: Linux has no release artifact; users run a built binary and
    link it into `~/.local/bin` with the palette install command. Do it when
    Knot is ready to run on other Linux machines: choose the package formats,
    ship `knot` on the `PATH`, a desktop entry and icon, and an update path.

- **D168 — Website screenshots and documentation** 🚧
  - Depends on: none
  - Description: The landing page has no screenshot, and the user-facing docs
    (extension guide, settings reference) are readable only on GitHub. The
    [website plan](plans/website.md) covers screenshots on the landing page and
    a generated documentation section covering getting started, configuration,
    the extension guide, and a feature tour.

- **D167 — Website blog and newsletter**
  - Depends on: D168, D035
  - Description: The website plan covers screenshots and documentation only. A
    blog and a newsletter need a publishing workflow, a feed, and a subscriber
    service, and have nothing to announce before the first release. Do it when
    Knot approaches a first release (D035): choose a static blog under
    `website/` with an RSS feed, and a newsletter provider that keeps
    subscriber data out of the repository.

## Lower priority

Items worth having that no current workflow needs. They follow the same shape
and may move into a section above when daily use asks for them.

- **D276 — Web views in tool windows without per-window wiring**
  - Depends on: none
  - Description: A web view shows in one window, so a package that puts one
    in a layout tool window watches for opened windows and updates each with
    its own view. Do it when a package first needs a web view in a tool
    window: the package registers a function once, and Knot calls it for each
    window's tool window to get that window's web view.

- **D283 — Web views on Linux X11**
  - Depends on: none
  - Description: Web views render on macOS and Windows; on Linux every
    session shows the error, because gpui 0.3.0's `x11` feature needs
    `zed-xim =0.3.0`, which crates.io lacks. The Xcb-to-Xlib parent handle,
    GTK initialization, and event pump are in place but untested. Do it when
    an X11 machine is available: try `[patch.crates-io]` pointing `zed-xim` at
    Zed's git repository and enabling `x11` in `knot-app` (else `gpui-pre` or
    waiting for gpui), then fix what the GTK child view needs: bounds,
    visibility, messages, and the X11 problems in `gpui-webview`'s `linux.rs`
    (`BadWindow` abort on drop, keyboard following the pointer, hover and
    clicks after removal). Then route keys as macOS does, through a
    `key-press-event` handler on the WebKitGTK widget, with click-to-focus,
    and paint overlay snapshots from WebKitGTK's `get_snapshot`.

- **D284 — Web view keys and overlays on Windows**
  - Depends on: none
  - Description: On Windows a package's web page shows, but it gets every
    key, so Knot's shortcuts do not work inside it, and gpui overlays such as
    the palette paint under it. Do it when a Windows machine is available:
    route keys through `KeyRouting` from WebView2's accelerator-key event as
    the macOS monitor does, focus the leaf on a click in the page, paste
    natively from the edit commands, and paint overlay snapshots from
    `CapturePreview`. Smoke-check the Try: composite.

- **D275 — No redraw for changes that change nothing visible**
  - Depends on: none
  - Description: After each edit Knot draws the editor again for the same
    revision: word-highlight clears its decorations even when none are shown,
    the editor notifies for any decoration replacement, and the status bar
    and window title refresh the whole window unchanged
    ([report](reports/performance.md#where-knots-typing-time-goes)). Skip
    those redraws. It saves frame work while typing; no latency gain was
    measured.

- **D107 — Package signing and verified publishers**
  - Depends on: D101
  - Description: Installs from a git link trust the URL alone. Add keys, a
    signature format, verified publishers, and a way for a source to vouch for
    content. Do it when installs are common enough that "trust this URL" is not
    a sufficient story.

- **D108 — Hosted package registry**
  - Depends on: D101
  - Description: Packages are discovered on a website and installed from git
    links. Add an artifact index, upload and publication, accounts, and
    in-editor search. Do it if git installs prove too risky or awkward, or if
    discoverability in the editor is worth owning a server.

- **D116 — Private package sources and per-project package sets**
  - Depends on: D101
  - Description: Installs cover public git links only. Add private
    repositories, SSH or token credentials in a platform keychain,
    filesystem-path sources, and per-project package sets. Each is a separate
    consent and storage problem. Do it when installs outgrow public links.

- **D206 — Remaining Ex commands**
  - Depends on: none
  - Description: The Ex line covers files, buffers, windows, line ranges, and
    `:sort`, but `:g` and `:v`, `:normal`, `/pat/` and `?pat?` addresses and `;`
    between addresses, `:reg` and `:jumps` (generated read-only tabs with
    line actions, as `:marks` is), `:map` and its variants, `:command`, `:!cmd`, `:r`, range filters,
    `:cd`, `:h`, `:&`, `:pu`, `:sort` with a pattern, and Vim buffer numbers in
    `:b` and `:bd` are missing. `:normal` and `:g` with a normal-mode command
    need replaying keys through the mode, as macros do, and `:g` and `:v` can
    reuse the search patterns of `@knot/vim`. Do it when daily Vim use reaches
    for one of them: add it inside the Vim package over existing primitives, or
    add the missing generic primitive first.

- **D194 — Preserve-case replacement**
  - Depends on: none
  - Description: Replace inserts its text as typed. Do it when replacing
    identifiers across case styles becomes common: add a preserve-case toggle
    to the Replace bar that adapts each replacement to its match's case, as VS
    Code's and IntelliJ's do.

- **D195 — Multi-line Find and Replace fields**
  - Depends on: none
  - Description: Find bar fields are single-line, so a multi-line query or
    replacement is typed as `\n` in regex mode. Do it when that is too awkward
    in daily use: let bar fields grow to several lines, and seed the query from
    a multi-line selection.

- **D011 — Remote filesystem providers**
  - Depends on: none
  - Description: The URI boundary is validated with local and memory providers.
    Do it when a specific remote workflow is selected.

- **D016 — Sandboxed workspace roots**
  - Depends on: none
  - Description: Local roots are trusted and intentionally follow symlinks. Do
    it when Knot opens untrusted workspaces under a security boundary.

- **D038 — Remote PTYs**
  - Depends on: none
  - Description: Local interactive sessions cover current terminal workflows.
    Do it when daily use requires remote shells: select transport,
    authentication, and disconnect behavior for a concrete workflow.

- **D057 — Extension and product localization (i18n)**
  - Depends on: none
  - Description: Contributed view titles, tree labels, status text, native
    prompt text, and the bundled registry's own strings are literal English.
    Extensions and personal config can pass arbitrary strings, but there is no
    locale source, message catalog, or lookup for native-owned product text. Do
    it when shipping a second language becomes a product requirement: define
    locale discovery, a catalog format with fallback, which strings are
    extension-owned versus application-owned, contribution-time versus
    call-time resolution, and how native product text such as "Projects"
    reaches the same mechanism.

- **D043 — Persistent terminal sessions**
  - Depends on: none
  - Description: Live local sessions survive view reconstruction, but not
    application exit. Restored terminal tabs start fresh shells in their last
    working directory. Do it when those tabs need their processes or scrollback
    to continue; persistent processes and grid restoration need a separate
    lifecycle contract.

- **D170 — Overlay mode for docked tools**
  - Depends on: none
  - Description: A tool is always docked, resizing the center. IntelliJ's
    "undock" mode slides a tool over the center without resizing it, which
    suits a wide tool opened briefly. Do it when daily use shows tools opened
    briefly and dismissed, where the center reflowing is disruptive: add the
    mode per tool as a placement, with focus loss dismissing it.

- **D012 — Persistent undo and history trees**
  - Depends on: none
  - Description: Session-local linear undo is sufficient for dogfooding. Do it
    when users need edit history across restarts or branching history.
    Byte-offset view state already survives restarts and project switches.

- **D009 — Binary buffers and encoding detection**
  - Depends on: none
  - Description: The first slice explicitly targets UTF-8 text. Do it when a
    concrete file workflow requires non-UTF-8 or binary inspection. With an
    encoding setting, map EditorConfig's `charset` to it in
    `@knot/project-settings`.

- **D171 — Binary file reads for extensions**
  - Depends on: none
  - Description: `files.readText` is text-only, because no consumer needs
    non-UTF-8 content, and a binary transport would be designed without one.
    Do it when a consumer needs non-UTF-8 file content: add a bytes read beside
    `readText`.

- **D030 — Accessibility bridge**
  - Depends on: none
  - Description: gpui has a public AccessKit bridge (`Element::a11y_role`,
    `write_a11y_info`), but no native surface (editor, trees, terminal,
    palette, pickers, menus, controls) publishes anything,
    though their semantic state is already retained. Do it when accessibility
    becomes a product priority, or a user needs a screen reader: give each
    native surface its roles and the editor its text and caret, starting from
    the semantic tree state.

- **D032 — Extension source maps**
  - Depends on: none
  - Description: Built JavaScript loads and reports generated source locations
    without mapping them back to authoring files. Do it when debugging built
    extensions requires errors and stack traces to identify the original source
    locations.

- **D130 — Syntax-scoped language configuration**
  - Depends on: none
  - Description: Editing configuration applies to a whole language, or to an
    injected language's layer. Some constructs need other values inside one
    language: JSX children comment with `{/* */}` rather than `//`, and
    auto-closing may differ inside template strings or attributes. Do it when
    toggle comment or auto-closing inside JSX, or another language's
    sub-context, gets in the way in daily use: add a per-language query that
    names syntax scopes and per-scope overrides of the editing configuration,
    as Zed's `overrides.scm` does.

- **D091 — Settings UI**
  - Depends on: none
  - Description: Settings are set from code. Definitions carry a type, default,
    and description so a UI can be built, but none exists. Do it when
    discovering or changing settings from code becomes the friction in daily
    use: build the UI as an ordinary extension over `settings.define`, `get`,
    `set`, and `observe`. It keeps its choices in extension storage and applies
    them again in `start()`, which beats `pre-init` and loses to `post-init`,
    so it must show when a later write overrides a choice. Also decide whether
    it lists undefined keys that hold values, to help spot typos.

- **D227 — Package unload signal**
  - Depends on: none
  - Description: A package cannot learn that another unloaded or restarted
    unless that package holds one of its disposables. Do it when a package
    needs to react to a provider leaving before its next call: add an
    observable package lifecycle event to the extension API, with its native
    side.

- **D224 — Improve entitlement management window**
  - Depends on: none
  - Description: Managing entitlements is a transient picker with one row per
    installed package: a state word, no per-entitlement detail, an immediate
    toggle with no confirmation, and no view of bundled grants. Revisit it
    when more entitlement kinds (D222) make the decision heavier or real users
    hit it: per-entitlement states, confirmations, and a persistent surface.

- **D147 — Key contexts on non-editor views**
  - Depends on: none
  - Description: Extensions set key contexts on editor views only. Terminals,
    the explorer, and contributed tree views resolve bindings by view
    kind alone. Do it when a consumer needs a modal tree, terminal, or
    contributed view, such as Vim keys in the explorer: extend the same
    lifecycle-owned contexts and fact-count resolution to that view.

- **D149 — Line ending facts and conversion**
  - Depends on: none
  - Description: Newlines take the buffer's first line terminator (see
    [core and buffers](architecture/core-and-buffers.md)), derived from the
    text, and nothing reports or changes it. The status bar ships without a
    line-ending item. Do it when a CRLF/LF workflow needs to see or convert a
    file's endings, or mixed endings cause trouble: decide whether the ending
    stays derived or becomes stored document state that can report mixed, add
    it to `DocumentInfo` as `documentChanged`, convert every terminator in one
    undo step, and add a status bar item (click: LF or CRLF). Keep it
    consistent with the final-newline insertion on save, which uses
    `line_ending()`. If new files get a configurable ending, map
    EditorConfig's `end_of_line` to it in `@knot/project-settings`.

- **D208 — Vim pane swap and rotate**
  - Depends on: none
  - Description: `ctrl-w x`, `r`, and `R` swap and rotate panes, which the
    workbench has no commands for. Do it when daily Vim use reaches for one:
    add the layout operations to the workbench in `knot-model`, expose them
    as commands, and bind the keys in the Vim package.

- **D223 — Vim replays that follow focus**
  - Depends on: none
  - Description: `.`, counted inserts, and macros replay an editor recording
    through the Vim package, and a replay targets the editor that started it:
    a macro stops when focus leaves that editor, because the package cannot
    observe focus changes while the replaying command awaits. In Vim a
    replay continues in whichever editor a recorded key moves focus to, so a macro
    can split, switch windows, or jump to another file and continue there.
    Do it when daily Vim use records a macro that crosses editors: listeners run during
    the replay, so follow focus changes in the
    package and retarget the remaining keys, stopping when focus leaves
    editors altogether.

- **D191 — Faster libghostty-vt builds**
  - Depends on: none
  - Description: The release archives are built for a baseline CPU. The
    Windows archive also has no SIMD, because MSVC has no tool that hides
    the simdutf and Highway symbols V8 links in other versions; macOS and
    Linux keep SIMD with only the `ghostty_*` API exported. Do it when
    terminal throughput matters: enable SIMD on Windows, for example by
    linking the DLL or a symbol-hiding step that works on COFF, and raise
    the CPU baseline per target, with runtime dispatch where the baseline
    must stay low.

- **D272 — Per-language word characters and a second block comment style**
  - Depends on: none
  - Description: Language editing configuration has no per-language word
    characters and only one block comment style. Do it when word selection in
    a language with unusual identifiers (CSS `-`, Lisp), or a bundled language
    with two block comment styles (Pascal's `{ }` and `(* *)`), needs them:
    extend the same registration as D131
    rather than adding a parallel one.
