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

## Checkpoint 1 — Report document and overlay removal ✅

Approved after manual review. Both reports open as highlighted Markdown
documents through `KnotWindow::open_report`, and the startup report groups
failures first; see the
[extension host reference](../architecture/extension-host.md#memory-diagnostics).
