# D054 — One generated-text surface

Source: [roadmap D054](../roadmap.md). Context: [generated
text](../architecture/semantic-ui.md#generated-text), [extension tree content
and actions](../decisions/semantic-ui.md#extension-tree-content-and-actions),
[composite views](../architecture/workbench-and-lifecycle.md#composite-views),
[layout tool windows](../architecture/workbench-and-lifecycle.md#layout-tool-windows),
[memory diagnostics](../architecture/extension-host.md#memory-diagnostics).

## Outcome

Generated text always shows in an ordinary editor on a read-only buffer. The
Version Control output gains keyboard movement, selection, Find, and Vim
motions, which its text frame never had, because the frame routed keys under its
own view ID and no editor binding reached it. The extension startup and memory
reports stop being untitled Markdown snapshots and become live read-only tabs:
the startup report follows every outcome and restart, and the memory report has
a Refresh button.

## Design

- **Text frames go.** `ViewContentKind::Text`, `TextView`
  (`src/app/text_view.rs`), the `kind: "text"` view content, the composite
  `text` member, `ViewRegistration.setText`, and the text-only registration
  options (`language`, `gutter`, `follow`, `embedded` for text) are removed. A
  package that wants generated text in a tool window registers a layout tool
  window with one `editor` member on a read-only `buffers.create` buffer, as
  composites already do for search results.
- **`follow` moves to the editor member.** `CompositeEditor.follow` (composites,
  layout tool windows, popovers, zones alike) makes that editor show the end of
  its buffer after each replacement of a read-only buffer's text. It is
  presentation, so it is per member, not a `setText` option.
- **The VCS output** becomes a layout tool window whose editor follows a
  read-only buffer the package replaces with `setText`. It loses settings
  resolved under its view ID (`vcs.output`): its editor resolves editor settings
  like any other.
- **Live native reports** open as a composite instance the application owns
  rather than a lifecycle: one editor member on a native read-only Markdown
  buffer, a center tab with preview behavior and no persistence, closure
  prompt, hot exit, or Reopen Closed Tab. Each window keeps at most one tab per
  report; Show Extension Startup Report, Show Extension Memory, and launch's
  failure report focus an open one instead of opening another.
  - The startup report replaces its text whenever the retained report changes:
    an outcome publishes or a package restarts.
  - The memory report's tab toolbar has a Refresh button running a native
    command that re-reads heap statistics into the captured tab's buffer.

## Exclusions

- No dedicated read-only presentation or second view kind for generated text;
  the editor surface is the only one.
- No timed refresh of the memory report.
- No new generated surface for `:reg`, `:marks`, and `:jumps` (D206); they can
  use generated views with line actions when D206 takes them.

## Deferred

None.

## Checkpoints

### 1. Following editors and the VCS output on a buffer ✅ (pending review gate)

Deliverables:

- `follow` on composite editor members, in the protocol, `knot.d.ts`, and the
  layout spec.
- `@knot/vcs` output as a layout tool window with a following editor on a
  read-only buffer; text frames still exist.

Validation:

- Product test: a following editor member in a layout tool window shows the
  end after each `setText`; a non-following one keeps its position.
- The VCS staging-log test reads the output through the layout's editor.

Review gate: run Git: Stage in a repository and Show Version Control Output;
the output scrolls to the newest block, and arrows, Find, and copy work in it.

**Implementation context:** member options parse in `src/app/view_layout.rs`
(`ContentSpec::Editor`, `Leaf::Editor`), mirroring `gutter`; the end reveal
mirrors `TextView::replace_text` (`src/app/text_view.rs`), triggered from the
buffer replacement in `Buffer::replace_generated_text` that `setText` on an
extension buffer reaches (`src/app/extensions/host/` buffer handlers).
`CompositeEditor` lives in `crates/knot-host/src/js/knot.d.ts`. The package side
is `extensions/@knot/vcs/src/output.ts` (`workbench.registerView` with
`content: { kind: "layout" }` and `view.update`). The test is
`crates/knot-ext-vcs/tests/vcs/changes.rs`
(`staging_logs_the_command_in_the_version_control_output`), which uses the
driver's `frame_text` in `src/app/product/driver/window.rs`; add a driver
helper that reads a layout tool window's editor text.

### 2. Remove text frames

Deliverables:

- Text frames removed from the protocol, host, workbench, layouts, key routing,
  rendering, and `knot.d.ts`, with their tests.
- Docs describe one generated-text path.

Validation:

- `just check`; the composite and layout tests that used `text` members use
  editor members on read-only buffers.

Review gate: the VCS output and search results still work; no `text` content
kind remains in `knot.d.ts`.

**Implementation context:** `ExtensionView::Text` and its matches in
`src/app/workbench.rs`, `src/app/product.rs`, `src/app/product/tools.rs`,
`src/app/product/render.rs`, `src/app/product/key_routing.rs`,
`src/app/product/driver/window.rs`, `src/app/view_tree.rs`,
`src/app/view_layout.rs` (`Leaf::Text`, `ContentSpec::Text`, `Source::Text`),
`src/app/extensions/host.rs` (`setText` frame handling, `contextual_selected_text`),
`src/app/extensions/host/composites.rs` and `handlers.rs` (embedded text
views), and `src/app/extensions/semantics.rs` (retained frame text).
`ViewContentKind::Text` is in `crates/knot-protocol/src/lib.rs`.
`EditorView::for_contributed_view` (`src/app/editor/view.rs`) goes if nothing
else uses it. Tests: delete `src/app/product/tests/text_frames.rs` and the
`text_view.rs` tests; adjust `composite.rs`, `contribution_clicks.rs`,
`languages.rs`. Docs: `docs/architecture/semantic-ui.md#generated-text`,
`docs/architecture/workbench-and-lifecycle.md` (composite leaves, tool frame
content), `docs/decisions/semantic-ui.md` (the text-frame paragraph of
extension tree content, and generated views), D206's "list surface, D054" in
`docs/roadmap.md`.

### 3. Live native reports

Deliverables:

- Startup and memory reports as application-owned composite tabs on read-only
  Markdown buffers, one per report per window, focused when reopened.
- The startup report follows the retained report; the memory report refreshes
  from its toolbar.

Validation:

- Product tests: Show Extension Memory twice focuses one tab; Refresh replaces
  its text; a package restart updates an open startup report; launch with a
  failed package opens the report tab and a later Show reuses it; closing a
  report tab never prompts and hot exit does not keep it.

Review gate: run Developer: Show Extension Startup Report, then Restart
Extension on a package, and watch the open report update; run Developer: Show
Extension Memory and press Refresh.

**Implementation context:** reports open through `open_report` in
`src/app/product/commands.rs` and `KnotWindow::open_report` in
`src/app/product.rs` (today `new_untitled_in_pane`); launch's path is
`open_report_after_failed_startup` in `src/app/product/launch.rs`. Open the tab
with the window's `open_composite` (`src/app/product.rs`), which needs no
lifecycle owner; the per-window report map keys a report to its tab and buffer
and drops the entry when the tab closes. Text comes from `startup_report_text`
and `memory_report` in `src/app/extensions/host.rs`; observe the startup report
where outcomes publish and where `src/app/product/extension_restart.rs`
restarts a package. The Refresh button is a `CompositeTab` toolbar button
(`src/app/view_layout.rs` `ToolbarButton`) running a new native command
declared like `show_extension_memory`. Set Markdown on the buffer as
`open_report` does today. Docs: `docs/architecture/extension-host.md` (startup
report, memory diagnostics), `docs/architecture/semantic-ui.md#generated-text`,
and the native diagnostic reports paragraph of `docs/decisions/semantic-ui.md`.
