# D138 — Extension startup report as an untitled document

Source: [roadmap D138](../roadmap.md#architecture-and-technical-debt).
Subsystem: [extension host](../architecture/extension-host.md) (startup report,
memory diagnostics).

## Outcome

Developer: Show Extension Startup Report opens the report as a new clean
untitled document titled "Extension Startup Report", as Developer: Show
Extension Memory does. Users can select, copy, and search it, and compare it
across runs. When a package failed, launch opens one such document in the
window it focuses. The window overlay, its toggle, and its rendering are gone.

## Design

- **Text.** `startup_report_text(cx) -> String` in
  `src/app/extensions/host.rs`, next to `memory_report`, renders the
  retained `StartupReportSnapshot` and the setting warnings:

  ```markdown
  # Extension startup report

  Installed extensions: `<root>`
  Status: loading — later entries pending   (only while not Complete)

  ## Failed

  - `@example/bad`, `<directory>`
    <cause>

  ## Loaded

  - `@knot/vim`, `<directory>`

  ## Setting warnings

  - <warning>
  ```

  Groups run Failed, Not loaded, Loaded, each in report order, and only
  non-empty groups appear. A nameless entry reads `<invalid package>`, and
  `Not loaded` entries carry their cause the way `Failed` entries do. A
  missing snapshot reads "No installed extension scan". The status line
  shows `scanning` or `loading` while startup is unfinished. The setting
  warnings section appears only when there are warnings.
- **Snapshot per run.** Each run of the command opens a new document holding
  the report as it is at that moment. Like the memory report, the text is the
  document's clean state, so closing it unedited never prompts and hot exit
  does not keep it. The document doesn't update live and has no refresh or
  toggle.
- **Command.** `extensions.show-startup-report` keeps its name and title. It
  moves to the `Workbench` participant and opens in the target pane through
  `new_untitled_in_pane`, mirroring `show_extension_memory`.
- **Launch.** When a package failed, launch opens a single report document,
  focused, in the window it focuses: the window a queued batch named, else
  the restored window that was active before. Other windows get nothing.
  Denied packages still don't open it.

## Exclusions

- No live-updating or read-only surface: a generated read-only surface is
  [D054](../roadmap.md).
- No change to the startup report model, Restart Extension, or the memory
  report.

## Checkpoint 1 — Report document and overlay removal

Deliverables:

- ✅ `startup_report_text` and the command opening it as an untitled document.
- ✅ `open_report_after_failed_startup` opens the document in the window launch
  focuses, instead of setting a flag on every window.
- ✅ Remove `KnotWindow::extension_report_open`, `toggle_extension_report`,
  `render_extension_report`, its call in `render.rs`, and the tab-drag
  guards in `tab_drag.rs` that check the flag.
- ✅ Update `docs/architecture/extension-host.md`: the startup report paragraph
  and the memory diagnostics section's shared document behavior.

Validation:

- ✅ Plain tests of `startup_report_text`: loaded, not-loaded, failed, and
  nameless entries; the unfinished-status line; the setting warnings section;
  a missing snapshot.
- ✅ Product tests: the command opens a clean "Extension Startup Report"
  document, and a second run opens another. A failed startup opens exactly
  one report, in the focused launch window, and a later window gets none. A
  clean startup and a denied package open none.
- ✅ Rewrite the existing tests that read `extension_report_open`
  (`tests/startup.rs`, `tests/editing.rs`, `tests/entitlements.rs`,
  `tab_drag/cross_window_tests.rs`) to check for the document, or drop them
  where they only exercised the overlay.
- ✅ `just check`.

Scope addition agreed during review: both reports are Markdown and open
with the Markdown language for highlighting, grouping the startup report
instead of keeping strict report order. The shared opening lives in
`KnotWindow::open_report`.

The rewritten restore test also checks that a failed startup opens the
report only in the previously active of two restored windows. The
tab-drag overlay test now blocks drops with the command palette.

Review gate (pending): run Developer: Show Extension Startup Report in the app, and
launch with a failing installed package.

Implementation context:

- Command: `src/app/product/commands.rs` `show_extension_report`, which
  becomes a copy of `show_extension_memory`'s body.
- Text: `src/app/extensions/host.rs` (`startup_report`, `setting_warnings`,
  `memory_report`, `StartupState`, `LoadResult` in
  `src/app/extensions/load`).
- Launch: `src/app/product/launch.rs` `open_report_after_failed_startup`,
  called from `open_launch_windows` before `cx.activate(true)`. That
  function already decides which window takes focus, so pick the same
  window there, for example by returning it or passing it in, rather than
  relying on `active_window`, because native activation may still be
  pending.
- Overlay: `src/app/product.rs` (field, initializer, toggle) and
  `src/app/product/render.rs` (`render_extension_report`, and the
  `startup_report`/`extension_report` locals in `render`).
- A `try.*` command in personal `post-init.js` is unnecessary: the review
  runs the real command directly.
