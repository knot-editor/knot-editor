# D281 — Restore a file's view state when it reopens

Status: 🚧 planned. Roadmap: [D281](../roadmap.md#features).

## Outcome

Opening a file that was opened before puts its new editor back where its
last editor left it: the selection, the scroll position, and the collapsed
folds. The new `workbench.restoreViewState` setting (boolean, default `true`)
turns this off.

## Design

- **What is restored:** the whole `EditorViewState` (anchor, caret, top,
  horizontal scroll, folds), the same value that window layouts and Reopen
  Closed Tab already restore. Offsets clamp to the current text, as the
  [layout decision](../decisions/workbench-and-lifecycle.md#window-layouts-and-restoration-by-position)
  already chose, so a file that changed on disk needs no check.
- **Key and scope:** one entry per file, keyed by the normalized resource URI,
  application-wide rather than per project (as Emacs `save-place` does, and
  unlike VS Code and JetBrains, which keep it per workspace). A file may belong
  to several projects, and nothing here needs to know about projects.
  Untitled documents are never recorded.
- **Storage:** a new keyed table in the application state database, one row
  per URI with its view state and a last-used time, rather than one JSON
  record rewritten on every change. It keeps the 1000 most recently used files
  and prunes the rest when it writes. Writes are debounced and flushed at quit
  like the other records; reads are synchronous from an in-memory cache loaded
  at startup.
- **When it records:** when an editor view of a file goes away, which means a
  tab closes, its window closes, a session is replaced, or Knot quits. When
  several views show the file, the last one to close wins. A crash loses only
  the state of files that were open, which hot exit already restores.
- **When it applies:** every editor tab that an ordinary open creates (Open,
  pickers, explorer, CLI, `workbench.openDocument`). This includes a file that
  is already open in another view, which gets the recorded state, not the live
  view's. Layout restore, Reopen Closed Tab, splits, and relocation keep their
  own state. A caller that sets a position after opening, such as go to
  definition, a search result, or `file:line`, overrides the restored state
  because it acts afterwards.
- **Setting:** `workbench.restoreViewState`, resolved in the document's scope.
  Off means neither recording nor applying. Existing entries are kept, not
  cleared.

## Exclusions and deferred

- Per-project memory: not planned; revisit if application-wide state proves
  wrong in use.
- Per-document settings and explicit language: they stay with layouts (D184).
- Undo history: not persisted (D012).

## Checkpoints

### 1. Keyed view-state store and setting 🚧

Deliverables: a keyed record store in the state database, a view-state memory
over it with least-recently-used pruning at 1000 files, and the registered
`workbench.restoreViewState` setting.

**Implementation context:**
- `crates/knot-model/src/state_database.rs` holds only single-row records
  (`schema`, `read`, `write`, `RecordStore`, `PendingRecord`). Add a keyed
  table kind (key `TEXT PRIMARY KEY`, version, payload, last-used) whose handle
  loads all rows once, caches them, and implements `PendingRecord` with
  pending upserts and deletes, so `flush_job` and debounced writes cover it
  unchanged. Mirror the existing tests (damaged rows read as absent, other
  tables stay readable, flush skips dropped stores).
- Put the view-state memory policy (put, get, touch, prune to the cap) in
  `knot-model` beside `EditorViewState` (`crates/knot-model/src/editor.rs`) or
  in a small new module, with plain tests.
- `src/app/record_store.rs` wraps the plain store with the executor; add the
  keyed handle there. Mirror `src/app/picker_queries.rs` for a global owned by
  `ApplicationState` and installed at startup.
- Setting: add the constant beside `WORKBENCH_PREVIEW_TABS` in
  `crates/knot-model/src/settings.rs`, register it with the other workbench
  settings, and add its row to the Workbench table in `docs/settings.md`.

Validation: model unit tests for the keyed table (round trip through a file,
upsert and delete, pruning order, damaged row, version change) and for the
memory policy.

Review gate: `just check`; read the new table's schema and the pruning test.

**Model:** Sonnet.

### 2. Record on close and apply on open

Deliverables: editor views of file documents record their state when they go
away, and new tabs from ordinary opens apply it, both gated by the setting.

**Implementation context:**
- Apply: `Workbench::attach_editor` in `src/app/workbench.rs` is the one path
  for new document tabs (`open_tab_for_document`, `open_document_in_center`,
  `open_preview_for_document`). Look up the document's URI and, when the
  setting is on, restore through `EditorView::editor().restore_view_state`, as
  `ArrangedView::create` does. Layout and Reopen Closed Tab go through
  `ArrangedView`/`insert_arranged` and stay untouched.
- Record: `Workbench::drop_ended_views` drops views whose tab closed;
  capture the view state of the editors it drops before they go. Window close
  (`KnotWindow::close_window` in `src/app/product.rs`), session replacement
  (`src/app/product/sessions.rs`), and quit drop whole workbenches, so record
  every open editor there too, before the state database flush that quit
  already runs. Relocation (`views.remove` in `workbench.rs` around the
  cross-window move) moves a view and must not record.
- Capture uses `EditorView::view_state` (`src/app/editor.rs`) and the
  document's resource URI from the `Documents` global; untitled documents are
  skipped.

Validation: product tests beside `src/app/product/tests/reopen.rs`: close and
reopen a file restores caret, scroll, and folds; a second window opening the
same file gets the recorded state; closing a window and quitting record; a
`file:line` open wins over the recorded caret; the setting off neither records
nor applies; Reopen Closed Tab and layout restore are unchanged.

Review gate: `just check`; in the app, fold a region and move the caret far
down a file, close its tab, reopen it from the file picker, and check the
caret, scroll, and fold come back; quit, relaunch with the tab closed, and
reopen it again.

**Model:** Opus — the recording hooks span tab close, window close, session
replacement, and quit, and must run before the quit flush and not fire on
relocation.

### 3. Documentation

Deliverables: the view-state memory described in
`docs/architecture/workbench-and-lifecycle.md` (beside window layouts) and
the editor view-state paragraph in `docs/architecture/editor-and-languages.md`;
a decision entry for application-wide keying and record-on-close in
`docs/decisions/workbench-and-lifecycle.md` with its index line in
`docs/decisions.md`; the plan and roadmap item removed.

Review gate: read the doc diff.

**Model:** Sonnet.
