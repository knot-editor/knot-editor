# Inject test seams instead of `cfg(test)` forks

Status: 🚧 in progress. Roadmap item [D323](../roadmap.md), from the
[architecture review](../reports/architecture-review.md#invasive-test-support-coupling-and-behavioral-divergence).

## Goal

Tests run the code that ships. No function body contains a test gate, no
production file carries a pile of test accessors, and the terminal commands
under test are the real ones. Nothing changes for users.

## Rules

Here "test gate" means `cfg(test)`, `cfg(feature = "test-support")`, and
`cfg!` of either.

- A test gate never appears inside a function body. That includes match arms,
  fields of a struct literal, and `cfg!(test)`.
- A test gate never selects between two versions of an item
  (`cfg(test)` beside `cfg(not(test))`): that is the same fork one level up.
- Gated items live in test modules. An owner that needs accessors has one
  `testing.rs` child module, which reads its private fields.

47 gates sit inside bodies today, and 308 gated functions sit in production
files. `docs/development.md` states the rules, and a script run by `just lint`
(alongside `scripts/check-test-calls.sh`) enforces them.

## Design

- **Behavior is injected.** The caller passes the value or the trait object:
  extension storage, the config and log directories, the default shell, the
  trash, the V8 platform, and the add-buffer chunk size.
- **Windows go through a `WindowHost`**, a trait object in a global with
  `show`, `activate`, `focus_changed`, and `ended`. Production compiles only
  `NativeWindows`. `HeadlessWindows` lives in the driver, tracks the windows
  opened headlessly, and treats every other window (including a native window
  that is still opening) as `NativeWindows` would. A native window that is
  still opening is then no longer marked active early in tests.
- **Counts are `tracing` events**, as `perf::trace_render` and `trace_paint`
  already are. Tests count them with a subscriber scoped to their thread,
  using a helper in `knot-model` so leaf and integration tests can keep
  callsites visible. New count events use `trace!` or a separate target
  suppressed by `DEFAULT_FILTER` so `KNOT_LOG=knot::perf=debug` stays clean.
  Rejected: counter fields compiled into production structs.
- **Held work is wrapped from outside.** The extension host reads its events
  from a stream it is given; the driver's stream can hold requests back.
  Engine tests install their gates as ordinary V8 callbacks.
- **Terminal stand-ins go.** Tests that only need a terminal open one through
  a helper over `new_terminal_running_in_pane`. Tests of the commands run
  against `@knot/chrome` in `knot-ext-workbench`.

## Exclusions

- `benches/tree.rs` keeps `required-features = ["test-support"]`: it needs
  gpui's own `test-support` to open a window.
- Moving product tests onto `TestWindow`, or from windowed to headless (D324).
- The size of the driver.

## Checkpoints

Each ends with `just check`. The review gate is the diff plus what is listed.

### 1. Inject extension storage 🚧

**Implementation context**
- `src/app/extensions/host.rs` `install(cx)` and `ProductExtensionHost::new`
  take the `Result<ExtensionStorage, String>`. `launch.rs` `run` passes the
  user root. Delete both `test_storage` functions and
  `set_test_storage_root` in `host/storage.rs`, and the `cfg_attr` on
  `ExtensionStorage::user_root`.
- About 190 tests call `host::install`; give them a driver `setup.rs` helper
  that installs with in-memory storage, and a variant that takes a directory
  for the callers of `set_test_storage_root`.

**Validation:** existing storage and startup tests.

**Review gate:** run Knot; extension state from before the change is still
there.

**Model:** Sonnet. Wide but mechanical.

### 2. Inject the directories and the shell

**Implementation context**
- `app::run` resolves the config and log directories before `logging::install`
  starts (passing the log directory to it), then passes them into
  `product::run` to install as a gpui global. `logging.rs` `log_directory` and
  `personal_config.rs` `user_config_root` become the resolvers, without
  `TEST_DIRECTORY` and `TEST_ROOT`. Readers: `application_log.rs`,
  `commands.rs`, `host/config.rs`, `launch.rs`.
- A global holds the default shell and its name, for `shell_name` and
  `TerminalSession::new` in `terminal/session.rs`. Tests install `/bin/sh`
  (`cmd.exe` on Windows); keep the comment on why.

**Validation:** existing startup, notification, and terminal tests.

**Review gate:** run Knot; the config and the log are still found, and a new
terminal runs your login shell.

**Model:** Sonnet.

### 3. `WindowHost`

**Implementation context**
- Gates to remove: `product.rs` `activate_window`, `end`, `follow_focus`;
  `product/launch.rs` `show_window`, `activate_shown_window`.
- `NativeWindows` wraps `show_native_window` and the native activation;
  its `focus_changed` and `ended` do nothing. `run` and the driver's
  `install_globals` install it.
- Move `HeadlessWindows` from `product.rs` to `product/driver/`, with
  `record_focused_tab` and the application-activation calls. Activate directly
  only for windows registered as headless, delegating all others to
  `NativeWindows`. The `setup.rs` `headless_window` helper works today without
  the global, so it installs `HeadlessWindows` if absent and registers the
  window into it without overwriting existing headless windows.

**Validation:** a new windowed test that a window is not active before its
native window attaches. Fix tests that relied on early activation, not the
host.

**Review gate:** opening, closing, and switching windows in Knot.

**Model:** Opus. Focus and activation order are subtle.

### 4. Explicit test windows and tools

**Implementation context**
- `TEST_WINDOW_IDS` and `test_window_id` in `product.rs`: the driver and tests
  keep the window's ID from when they opened it. Some ask after the window
  closed, so a lookup in `ApplicationWindows` is not enough.
- `TestToolInEveryWindow` in `product/tools.rs`, read in
  `observe_application`: its users (`window_restore.rs`, `sessions.rs`)
  register the tool from test setup, by observing new windows.
- Move `ensure_test_tool` and its companions from `tools.rs` to the driver.

**Validation:** the window restore, session, and observation tests.

**Model:** Sonnet.

### 5. Open test terminals without commands

**Implementation context**
- A test helper registers the Terminal container and opens a terminal through
  `new_terminal_running_in_pane`, in place of `NEW_TERMINAL_COMMAND`.
- Switch the tests that only need a terminal: in `product/tests/`,
  `terminal.rs`, `closure.rs`, `autosave.rs`, `observation.rs`,
  `operations.rs`, `resource_drop.rs`, `tools.rs`, `keybindings.rs`,
  `dock_header.rs`, `stripes.rs`, `tool_layout.rs`; and `tab_drag/tests.rs`.
- The stand-in commands stay until the next checkpoint.

**Validation:** the switched tests.

**Model:** Sonnet.

### 6. Test the real terminal commands and delete the stand-ins

**Implementation context**
- Move the tests of `terminal.new`, `terminal.new-in-center`, and
  `builtin.terminal.toggle` semantics (starting directory, toggle, maximized
  toggle, the stripe's new tab) from `product/tests/terminal.rs` to
  `crates/knot-ext-workbench/tests/workbench/chrome.rs`. Skip what that file
  or `extensions/@knot/chrome/test/terminal.test.ts` already covers, and
  extend `TestWindow` where it cannot observe a result.
- Delete the `#[cfg(test)]` stand-in `#[command]` functions in
  `product/commands.rs`, drop `#[cfg(not(test))]` from `NEW_TERMINAL_COMMAND`
  and `TOGGLE_TERMINAL_COMMAND` (which menus and keymaps use), and delete the
  fallback in `stripes.rs` `run_new_tab` and the container registration in
  `KnotWindow::new`.

**Validation:** the moved tests; list in the commit any test dropped as
already covered.

**Model:** Opus. Deciding what is already covered takes judgment.

### 7. Count with `tracing`

**Implementation context**
- Replace `work_counts.rs`, `paint_count` (`editor/view.rs`, `paint.rs`),
  `whole_text_reads` and `syntax_queries` (`knot-model` `buffer.rs`), `QUITS`,
  and `quit_requested` (`extensions/consent.rs`) with trace events. Reuse
  `knot_model::perf`'s existing render and paint events; emit the rest at
  `trace!` or under a separate target suppressed by `DEFAULT_FILTER` so
  `KNOT_LOG=knot::perf=debug` frame traces stay clean. One trace event in
  `quit_after_storage` replaces both `QUITS` and `quit_requested`.
- Move `keep_callsites_visible_to_scoped_subscribers` down to `knot-model`
  (available under `test-support`) so `knot-model` unit tests and `knot-ext-*`
  integration tests calling `work_per_key` can use it. One test subscriber
  counts events by name and field; counts that were per buffer or per view
  need an identity field on the event.

**Validation:** the existing tests that assert these counts, unchanged in what
they require.

**Model:** Opus. Callsite caching can make counts flaky.

### 8. Hold and observe host events from outside

**Implementation context**
- `ProductExtensionHost::new` takes a stream of `ExtensionEvent` instead of
  the inbox. The driver's stream holds the requests of a named operation and
  sends them on release, replacing `held_operation` and
  `deferred_view_requests`; `hold_requests` and its companions move from
  `host/testing.rs` to the driver.
- `application_events` in `host/observation.rs` becomes a gpui event the host
  emits, which the driver subscribes to.

**Validation:** the tests using held requests and
`take_application_events`.

**Model:** Opus. Ordering between held and later events matters.

### 9. Engine gates, panics, and the V8 platform

**Implementation context**
- `engine/mod.rs`: remove `barrier`, `entered`, and `command_start_gate` from
  the local state. The two test callbacks carry their gate as V8 function data.
  Tests that used `command_start_gate` block in such a callback instead.
- `EngineWork::Panic`: a V8 callback cannot unwind, so inject one hook that
  runs at the start of a turn.
- `initialize` takes the V8 platform; tests pass the unprotected one.
  Remove the gated `worker_count` field from `scheduler.rs` `Shared`;
  `SchedulerPool::worker_count` reads `self.workers.lock().len()` directly.

**Validation:** the engine, pool, and scheduler tests.

**Model:** Opus. V8 and concurrency.

### 10. Engine tests load real modules

**Implementation context**
- Delete `EngineWork::Script`, `EngineWork::FixtureModule`,
  `RootEvaluation::Script`, and the test-only `source: Option<Arc<str>>`
  branch in `RootEvaluation::Module` (`engine/execution.rs`, `engine/capsule.rs`).
- `execute_fixture_module` loads a single-file `ModuleGraph` through the real
  package loader.
- `execute` calls that inspect JS expression values after a turn move to an
  `eval_script` helper in `engine/testing.rs` outside `EngineWork` and
  `RootEvaluation` (works even after `load_package`, without mutating
  `ModuleRegistry`). The remaining calls that specifically test queued or
  concurrent worker turns use a single-file `ModuleGraph` or a registered
  command.

**Validation:** the engine and pool tests.

**Model:** Opus. Script and module evaluation differ in scope and timing.

### 11. The remaining gates in bodies

**Implementation context**
- `knot-model` `filesystem/local.rs`: `Trash` becomes a trait object; the
  scratch one lives in a test module.
- `knot-core` `buffer.rs`: the paired `ADD_CHUNK_SIZE` becomes a constructor
  value.
- `knot-protocol` `declarations.rs`: compile `handler_type` always.
- `app/mod.rs` `allow_thread_wakeups`: delete it, and allow parking in the
  driver and in the tests that start sessions without it.
- `typography.rs` `report_missing_family`: skip a text system that lists no
  fonts in every build, inside the closure that runs once per family, since
  painting calls the function.
- Clean up the remaining `cfg_attr(not(test), allow(dead_code))` gates on
  `CommandExecution` (`src/app/mod.rs`) and `OpenCommit::Workspace`
  (`src/app/product.rs`).
- State the rules in `docs/development.md` and add a check script to `just lint`
  enforcing no test gates in function bodies and no paired `cfg`/`cfg(not)`
  items.

**Validation:** `just check` passes with the new lint script enabled.

**Model:** Sonnet.

### 12. Accessors of the leaf crates

**Implementation context**
- `knot-host` (`scheduler.rs`, `engine/`, `pool.rs`, `timers.rs`),
  `knot-model` (`buffer.rs`, `editor.rs`, `filesystem/`, `keymaps.rs`),
  `knot-core`, and `knot-protocol`.
- Delete accessors without users or that duplicate a production method. Move
  the others to the owner's `testing.rs`, as
  `src/app/extensions/host/testing.rs` does. Moved private methods need
  explicit visibility. Where only some are used outside the crate, a second
  `cfg(test)` `impl` block in the same file avoids dead-code warnings.

**Validation:** `just check`; no assertion changes.

**Model:** Sonnet.

### 13. Accessors of views and editors

**Implementation context**
- As the previous one, for `src/app/`: `tree_view.rs` (27 gates), `view_layout.rs`,
  `layout_view.rs`, `composite_view.rs`, `picker.rs`, `web_view.rs`,
  `popup_menu.rs`, `scrollbar.rs`, and `editor.rs` with `editor/`.

**Validation:** as the previous one.

**Model:** Sonnet.

### 14. Accessors of the product and extension host

**Implementation context**
- As the previous one, for `product.rs`, `product/`, `extensions/`, and the rest of
  `src/app/`.

**Validation:** as the previous one; a search finds gated functions only in test modules.

**Model:** Sonnet.

### 15. One set of test helpers

**Implementation context**
- `product/tests.rs` and `product/driver/` both press keys, type, read
  notices, wait for startup, and dispatch commands. Keep one implementation in
  the driver, over `Entity<KnotWindow>`, that `TestWindow` and the product
  tests call. Helpers with no driver counterpart stay in `tests.rs`.
- Drop the fixed section from the architecture review, move the `WindowHost`
  and injection rationale to `docs/decisions/platform.md`, update
  `docs/architecture/`, and delete this plan and the roadmap item.

**Validation:** the product tests and the `knot-ext-*` suites.

**Model:** Sonnet.
