# Architecture review

December 2026. Review of the codebase across three areas: extension ↔ native
calls, test architecture, and code duplication / maintenance. Current boundaries
live in [architecture.md](../architecture.md); follow-up work is tracked in the
[roadmap](../roadmap.md).

## 1. Extension ↔ native calls

What already works well: direct V8→Rust inbound decoding (`DeclarationReader` +
`#[derive(HostArguments)]`), non-blocking foreground revalidation
(`HostContext::foreground`), zero-copy `TextSnapshot` externalization, error
code and argument-type drift guards, and ack-based coalescing for high-frequency
native events.

### State-machine bugs and foreground blocking

- **`reject_pending_for_root` races with queued responses.**
  `RuntimePool::respond` (`crates/knot-host/src/engine/pool.rs:622-644`) marks
  `pending.response_queued = true` and enqueues `EngineWork::HostResponse`.
  `reject_pending_for_command` (`crates/knot-host/src/engine/capsule.rs:1445-1474`)
  preserves `PendingRequest` when `response_queued` is true, but
  `reject_pending_for_root` (`capsule.rs:1422-1443`) unconditionally removes it.
  When `cancel_provider_turn` (`capsule.rs:728`) or a rejected invocation
  (`capsule.rs:1252`) races with an already-queued response,
  `resume_response_turn` (`capsule.rs:1058-1061`) hits `None` and returns
  `TurnOutcome::Fatal("host response lost its pending request")`, killing the
  entire extension lifecycle.
- **Keybinding batch failure leaks deferred `PendingRequest`s.** While a
  keybinding batch is pending, unrelated responses are parked in
  `deferred_responses` (`capsule.rs:1042-1046`). On batch failure
  (`capsule.rs:1089-1091`), `deferred_responses.clear()` drops those replies
  without removing or rejecting their `pending` entries, hanging unrelated
  invocations and leaking `v8::Global<v8::PromiseResolver>` handles.
- **`cancel_provider_turn` does not drain unhandled rejections.** Unlike
  `cancel_command_turn` (`capsule.rs:789`), `cancel_provider_turn`
  (`capsule.rs:698-755`) skips `settle_turn`, leaving rejections thrown by
  provider abort listeners in `local_state.rejections` to be misattributed to or
  cleared by a later turn.
- **`ExtensionPool::unload` blocks the gpui foreground thread on V8 teardown.**
  `ProductExtensionHost::unload_lifecycle` (`src/app/extensions/host.rs:384-389`)
  and `on_release` (`host.rs:317-331`) call `pool.unload(key)` on the UI thread.
  `RuntimePool::unload` (`crates/knot-host/src/engine/pool.rs:815-835`) calls
  `finalizer.finalize(..., true)` → `capsule.dispose_with_error`
  (`capsule.rs:1592-1635`) synchronously on the caller's thread, blocking on
  `capsule.data.lock()` until an active worker exits V8, then running a
  microtask checkpoint and dropping the isolate on the UI thread.

### Multi-pass JSON encoding

- **Every JSON `HostSuccess` response is encoded and validated twice.**
  `Responder::respond` calls `encode_json`
  (`crates/knot-protocol/src/declarations.rs:277-300`: `serde_json::to_value` +
  recursive 53-bit exactness walk). `declared_response_to_v8`
  (`crates/knot-host/src/engine/marshal.rs:1182-1219`) then calls
  `encode_json(value)` a second time (deep-cloning and re-walking
  `serde_json::Value`), then `serde_json::to_string`, `dynamic_v8_string`, and
  `v8::json::parse`. `host_failure_exception` (`marshal.rs:1169-1193`) repeats
  the same text round-trip.
- **`callContract` performs 6 JSON serialize/parse passes per reply.** Provider
  JS `JSON.stringify` (`crates/knot-host/src/js/bootstrap/contracts.ts:33`) →
  Rust `String` → `serde_json::from_str` for schema validation
  (`src/app/extensions/host/handlers/contracts.rs:226`) → `HostSuccess for
  String` wraps it in `Value::String` → `declared_response_to_v8` double-escapes
  it via `serde_json::to_string` → `v8::json::parse` unescapes it → caller JS
  `JSON.parse` (`contracts.ts:357`).
- **Surface callbacks (`encodeAnswer`) round-trip through JSON.**
  `encode_answer_callback` (`marshal.rs:250-270`) decodes V8 directly into
  `PickerAnswer`/`PickerLevel`/`FieldFeedback`, then `knot_protocol::answers::encode`
  (`crates/knot-protocol/src/answers.rs:20-26`) serializes it back to JSON text
  for JS to return `{ result: text }`, which `show_picker`
  (`src/app/extensions/host/handlers/transient.rs:451-456`) immediately
  deserializes back into the same struct. By contrast, `answerTree`
  (`marshal.rs:273-294`) stashes the decoded `TreeChildrenPage` directly on
  `ActiveCompletion::Tree` with zero JSON round-trip.

### Type safety, coupling, and resource bounds

- **Zero-arg ops and all return types are untyped on the TS side.**
  `OperationRegistry::typescript` (`declarations.rs:514-535`) omits the 14
  zero-argument (`()`) operations from `HostOperations`, and
  `OperationArguments<O extends string>`
  (`crates/knot-host/src/js/bootstrap/requests.ts:7-8`) maps any unknown `O` to
  `[]`, so misspelled or deleted zero-arg op names pass `tsc`. Every `request()`
  returns `Promise<Native>` (`type Native = any` in
  `crates/knot-host/src/js/native.d.ts:7,19`), leaving return-type drift
  unchecked.
- **Inverted link-time coupling via `inventory` and leaked `v8` dependency.**
  `knot-host` relies on `inventory`-registered `OperationDescriptor`s defined in
  downstream `knot` (`capsule.rs:1388` hardcodes
  `registry().get("mutateKeybindings").expect(...)`). This forces 5,220 LOC of
  engine tests into `knot` (`src/app/extensions/host/engine_tests.rs`), requires
  exposing `knot-host` internals under `test-support`, creates a two-pass
  `just operation-types` bootstrap cycle, and pulls `v8` into root `Cargo.toml`
  `[dependencies]` solely for one test at `engine_tests.rs:2155-2173`.
- **Unbounded JS handle interning maps.** `buffers`
  (`crates/knot-host/src/js/bootstrap/buffers.ts:7,85,163`) and
  `windowTargets`/`panesByKey`/`presentationsByKey`/`viewNodesByKey`
  (`crates/knot-host/src/js/bootstrap/targets.ts:9-13`) retain every handle ever
  seen for the isolate's lifetime with no eviction on close/dispose.
- **Unbounded channels and queues.** `EngineEvent` uses
  `mpsc::unbounded_channel` (`pool.rs:117`) and `Extension::tasks` is an
  unbounded `VecDeque` (`crates/knot-host/src/scheduler.rs:256`); tracked under
  roadmap `D019`.
- **Minor overhead and duplication:** `ProductExtensionHost::handle_request`
  (`src/app/extensions/host.rs:514-534`) spawns a detached `gpui::Task` + boxed
  future even for synchronous foreground reads; plain-JSON validation is
  duplicated in JS (`bootstrap/values.ts:40-74`) and Rust
  (`marshal.rs:829-987`); 62 manual `impl HostSuccess` blocks exist across
  `declarations.rs` and `handlers/*.rs` (only `TextSnapshot` needs custom
  encoding).

---

## 2. Tests architecture

Snapshot: **1,816** pure Rust `#[test]`s (1,207 in `knot-model`, 116 in
`knot-core`, 103 in `knot-host`, 252 in `knot`, 138 across leaf crates) +
**826** TS `node:test`s against the fake host + **1,734** `#[gpui::test]`s
(1,240 in `knot`, 251 in `knot-ext-vcs`, 169 in `knot-ext-workbench`, 47 in
`knot-ext-vim`, 28 in `knot-app`, 2 in `knot-ext-languages`) + ~1,972 JSONC
behavior cases.

### Compile/link fan-out

- **7 empty test binaries (6 linking `knot` + `gpui` + `v8`).** `cargo nextest`
  builds 31 test binaries (16 heavy). `[lib]`/`[[bin]]` targets omit
  `test = false` while having 0 unit tests in `crates/knot-app/Cargo.toml`
  (lib + bin), the 4 `crates/knot-ext-*/Cargo.toml` libs, and
  `crates/knot-grammars/Cargo.toml`.
- **Unconsolidated integration binaries.** Unlike `knot-ext-*` (each consolidated
  into one `tests/<domain>/main.rs`), `crates/knot-app/tests/` compiles 3
  separate full-stack binaries (`bundled_packages.rs`, `vcs_integrations.rs`,
  `vim_integrations.rs`), and `crates/knot-terminal/tests/` compiles 6 separate
  binaries linking `libghostty-vt`.

### Invasive `test-support` coupling and behavioral divergence

- **303 `#[cfg(...feature = "test-support"...)]` gates across production code**
  (`knot`: 130, `knot-host`: 106, `knot-model`: 55, `knot-protocol`: 8,
  `knot-core`: 4).
- **Silent production behavior mutation under `test-support`.**
  `src/app/extensions/host/storage.rs:64-85` switches `ProductExtensionHost`
  from user-root SQLite to in-memory via `#[cfg]` instead of dependency
  injection; `crates/knot-host/src/scheduler.rs:188-203` allocates an extra
  `mpsc` channel per completion; `marshal.rs:117-122` adds a lock check on every
  V8 host request callback.
- **`#[cfg(test)]` divergence.** `src/app/product/commands.rs:28-35` and
  `src/app/product/stripes.rs:296-300` register native stand-ins for
  `@knot/chrome` terminal commands only under `#[cfg(test)]`, so `knot` unit
  tests exercise different command/stripe code than production and `knot-ext-*`
  tests.
- **4,679-LOC test driver compiled inside `knot`** (`src/app/product/driver/` +
  `src/test_support/`, with `driver/window.rs` alone at 2,004 LOC) requiring 130
  `pub(crate)` test-hook getters across `src/app/`. `benches/tree.rs` is also
  coupled to `test-support` via `knot::test_support::LongTree`.

### Determinism, soundness, and hygiene

- **Fake clock advanced inside `wait_until` loops** (violating
  `docs/development.md:278-281`): `crates/knot-ext-vcs/tests/vcs/compare.rs:989-999`
  (2 loops) and `crates/knot-ext-workbench/tests/workbench/search.rs` (6 loops).
  Root cause: the driver cannot wait until V8 has processed input and scheduled
  its timer.
- **Raw clock/sleep bypasses:** 62 raw `advance_clock` calls across 23 files
  bypass `test_support::advance`; 23 `thread::sleep` calls remain (fixed 100–300ms
  waits and hand-rolled `for _ in 0..200 { settle(cx); sleep(10ms); }` loops
  instead of `wait_until`).
- **10 `unsafe { std::env::set_var(...) }` calls** across
  `crates/knot-ext-vcs/tests/vcs/repo.rs:30`,
  `crates/knot-app/tests/vcs_integrations.rs:63`,
  `crates/knot-app/tests/vim_integrations.rs:383`,
  `src/app/product/tests/processes.rs:647`, and
  `crates/knot-terminal/tests/environment.rs:16-21`. Undefined behavior under
  multi-threaded `cargo test`, which CI's macOS/Windows `platforms` job runs.

### Top-heavy GPUI+V8 layer, leaks, bottlenecks, and duplication

- **109 `add_window_view` calls remain across 22 files** despite leaking the
  app, threads, and PTYs (worst: `src/app/terminal/mouse_tests.rs` with 26
  PTY-spawning calls; `src/app/editor/tests.rs` 21; `editor/tests/gutter.rs` 18;
  and 9 still in `src/app/product/tests/`).
- **Overuse of windowed setups and full-stack tests:** `src/app/product/tests/`
  uses 269 windowed vs 166 headless setups; several `knot-ext-vcs` files
  (`branches.rs`, `compare.rs`, `remotes.rs`, `panel.rs`) open native windows
  for entire suites where 0–1 tests need one. `knot-ext-vcs` grew to 251 full
  GPUI+V8 tests (up 2.7× since Nov 2026), many testing picker/menu/state logic
  suited for `@knot/vcs` / `@knot/git` `node:test` suites.
- **Single-test bottleneck in `knot-ext-languages`:**
  `crates/knot-ext-languages/tests/languages/main.rs:16-36` runs all 8 topics
  (~1,200 cases across 135 JSONC files) inside one `#[gpui::test]` — no
  `nextest` parallelism, and topic 1 failing skips the remaining 7 topics.
- **Hardcoded lists and platform gaps:**
  `crates/knot-app/tests/bundled_packages.rs:12-50` hardcodes 37 of 44 bundled
  packages (omitting `bookmarks`, `chrome`, `diff`, `explorer`, `git`,
  `notifications`, `vcs`); PR CI (`.github/workflows/ci.yml:118-131`) runs full
  tests only on Linux, running 14 hand-picked `cargo test` commands on
  macOS/Windows; `scripts/extensions/testing/host/api.ts:45` hardcodes
  `platform: "macos"`; `scripts/extensions/testing/register.mjs:11-19` hardcodes
  4 contract packages.
- **Helper & fixture duplication:** 4 diverging copies of `isolate_git()`/`git()`;
  `crates/knot-app/tests/vcs_integrations.rs:163-253` duplicates `FakeRepository`
  and `include_str!`s `../../knot-ext-vcs/tests/vcs/fake.js`;
  `crates/knot-app/tests/vim_integrations.rs` duplicates `vim.rs` helpers;
  `src/app/product/tests.rs` (709 LOC) maintains a second internal driver
  paralleling `src/app/product/driver/`; `&'static [BundledSource]` and
  `debug_bounds(&'static str)` force 70 `Box::leak` calls.
- **Under-tested coupled areas:** `knot-webview` (12 unit tests, no native
  attachment/IPC test), `knot-cli` (4 arg-parse tests, no socket handoff test),
  and GPUI-coupled layout/view modules (`view_layout.rs`, `design_system.rs`,
  `transient.rs`, `composite_view.rs`, `layout_view.rs`).

---

## 3. Code duplication and maintenance

### Inverted "thin gpui shell" invariant

`docs/architecture.md` states `src/app` is a thin shell over `knot-model`, where
validation, protocol/model conversion, scope, and revalidation live. In non-test
production code, `src/app` is **73,584 LOC** vs **42,793 LOC** in
`crates/knot-model/src`:

- **Wire protocol and validation in `src/app`:**
  `src/app/extensions/host/handlers/` (8,965 LOC across 16 files) defines ~200+
  `HostArguments`/`HostError`/`ArgumentValue` wire types and validation;
  `src/app/extensions/host/composites.rs` (1,202 LOC) owns composite layout wire
  types and validation; `src/app/view_layout.rs` (2,815 LOC) and
  `src/app/view_controls.rs` (1,406 LOC) interleave gpui layout/rendering with
  `ArgumentValue` decoders and TS typegen (`ToolbarButton`, `Toggled`);
  `src/app/product/sessions.rs` (972 LOC) owns session replacement wire types
  and staging/revalidation policy; `src/app/extensions/semantics.rs` (1,156 LOC)
  owns contributed view and watch state machines.
- **Platform `unsafe` and URI parsing leaked into `src/app`:**
  `src/app/extensions/process.rs:84-142` (`unsafe pre_exec` + `libc::setsid()`
  login shell env probe — belongs in `knot-process`);
  `src/app/terminal/process.rs:4-43` (`unsafe libc::proc_pidinfo` / `/proc` cwd
  lookup — belongs in `knot-terminal`); `src/app/product.rs:4061-4070`
  (`resource_title` pulls `percent-encoding` into `knot` for a URI decode that
  belongs on `knot_model::resource::ResourceUri`).

### God files, overgrown structs, and marathon functions

| Kind | Hotspots |
| --- | --- |
| Non-test files | `src/app/product.rs` (4,074 LOC, 187 fns), `src/app/view_layout.rs` (2,815), `crates/knot-model/src/workbench.rs` (2,172), `crates/knot-host/src/engine/capsule.rs` (2,103), `crates/knot-protocol/src/lib.rs` (2,048 / 127 public types), `src/app/tree_view.rs` (2,011), `src/app/product/commands.rs` (1,763), `knot-model/src/{editor,editor/wrap,buffer}.rs` (~1,750 each), `extensions/@knot/vim/src/normal.ts` (1,530) |
| Overgrown structs | `ProductExtensionHost` (60 fields, `src/app/extensions/host.rs:190-283`), `KnotWindow` (55, `product.rs:821-909`), `EditorState` (51), `EditorView` (39), `TreeItem` (30), `BufferModel` (29) |
| Single functions | `src/app/editor/paint.rs::paint` (1,127 LOC), `src/app/tree_view.rs::render` (722), `src/app/product/render.rs::render_pane` (499), `knot-model/src/editor/editing.rs::execute_editing_command` (323), `src/app/view_controls.rs::render` (318), `src/app/terminal/view.rs::paint` (292) |

### Drifted fake JS host and brittle sync tests

- `scripts/extensions/testing/host/` is a ~2,700-LOC hand-maintained TS mirror
  of the extension host. `scripts/extensions/testing/host/native.ts` has already
  silently drifted from `knot-model`:
  - `NATIVE_ICON_NAMES` (`native.ts:60`): **9** icons vs **83** in
    `crates/knot-model/src/icons.rs`.
  - `NATIVE_SETTINGS` (`native.ts:63-106`): **42** settings vs **55** in
    `crates/knot-model/src/settings.rs`.
- Five brittle `include_str!` string-splitting tests guard the remaining tables
  across crate boundaries (`theme.rs:708-769`, `syntax/grammars.rs:71`,
  `settings/tests.rs:544`, `completion.rs:837`, `declaration_tests.rs:21`).

### Crate and dependency hygiene

- **`knot-cli` links all of `knot-model`** (`crates/knot-cli/Cargo.toml:18`): a
  190-LOC CLI launcher only uses `entry` and `launch_socket`, yet pulls in
  `tree-sitter`, 28 vendored C grammars (`knot-grammars`), `rusqlite`,
  `imara-diff`, `rayon`, `ignore`, `grep-*`, `notify`, `nucleo-matcher`,
  `tokio`, `trash`, and `regex-automata`.
- **Root `Cargo.toml` dependency leaks:** `v8` (single test in
  `engine_tests.rs`), `unicode-width` (0 usages), non-optional test-only
  `tempfile` and `jsonc-parser`, unconditional `libc` (even on Windows, only
  used by the 2 leaked Unix helpers), and `interprocess` (used once at
  `src/app/product/launch.rs:577` to name a type returned by `knot-model`).

### Concrete duplication and robustness hotspots

- **Duplicate Rust DTOs and wrappers:**
  - `PickerTab`, `PickerSection`, `PickerAction`, `PickerToggle` are duplicated
    field-for-field between `crates/knot-protocol/src/lib.rs:892-960` and
    `crates/knot-model/src/picker.rs` / `picker/session.rs`.
  - Three SQLite open/schema-check wrappers: `recovery.rs:219-265` and
    `extensions/storage.rs:334-374` duplicate ~40 lines of pragmas and schema
    verification, while `state_database.rs:251-271` implements a third wrapper
    omitting `busy_timeout`, `synchronous`, and `journal_mode`.
  - Boilerplate: 62 manual `impl HostSuccess` blocks, 33
    `impl From<AccessError>` blocks, 63 manual
    `ExtensionKey::new(context.request.extension, context.request.lifecycle)`
    calls, ~12 copy-pasted `u64` ID newtypes in `knot-protocol/src/lib.rs`,
    `Modifiers` defined 3 times (`knot-model`, `knot-terminal`, `knot-webview`),
    `ExitStatus` defined twice (`knot-process`, `knot-terminal`).
  - Native view UI: manual scrollbar hover/drag state machines in both
    `src/app/editor/` and `src/app/terminal/view.rs` (instead of shared
    `scrollbar::over_list`), and three near-identical resize-drag structs in
    `src/app/product.rs:1000-1026`.
- **Duplicated & diverging TS across bundled packages (`extensions/@knot/*`):**
  - `isGone(error)` copied 7 times across 6 packages with 4 different error-code
    sets (`outline`, `bookmarks`, `vcs`, `word-highlight`, `diff`, `welcome`).
  - URI trimming/containment helpers reimplemented 6+ times with inconsistent
    handling of `"file:///"` (`extensions/lib/tree/src/uri.ts:4-6` and
    `projects/src/inference.ts:8-10` strip `"file:///"` to `"file:"`).
  - `utf8Length` implemented 3 ways (`vim`, `search`, `find`); `rowId`/`parseRowId`
    repeated 3 times (`explorer`, `search`, `search-everywhere`).
  - Hand-copied cross-package contract `.d.ts` files (`git/src/vcs.d.ts`,
    `vcs/src/diff.d.ts`, `vim/src/bookmarks.d.ts`,
    `vim/src/search-everywhere.d.ts`) with no drift check (overlaps with `D242`).
- **Non-test `.unwrap()`/`.expect()` hotspots (479 calls across 107 files):**
  29 stringly-typed native setting `.expect()` calls in `src/app/settings.rs`;
  render/lifecycle `.unwrap()`s in `src/app/product/render.rs` (9), `open.rs`
  (9), `product.rs` (8); and 50 `std::sync::Mutex::lock().unwrap()` calls across
  `state_database.rs` (26), `extensions/storage.rs` (13), and `recovery.rs` (11)
  (unlike `knot-host`, which uses non-poisoning `parking_lot::Mutex`).
