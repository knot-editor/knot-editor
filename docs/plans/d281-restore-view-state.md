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

### 1. Keyed view-state store and setting ✅

A keyed table kind in the state database (`KeyedStore`, with last-used pruning),
the app-level `ApplicationViewStateMemory` (1000-file cap, installed at
startup), and the `workbench.restoreViewState` setting ([settings](../settings.md)).
Nothing records or applies state yet; `recall`, `remember`, and `schedule`
carry `#[allow(dead_code)]` until checkpoint 2 uses them.

### 2. Record on close and apply on open ✅

Ordinary opens, including replacing a tab's document, apply the recorded
state (`Workbench::attach_opened_editor`); splits, Reopen Closed Tab, and
layout restore keep their own. Tab close, preview and session replacement
record in `drop_ended_views`, window close in `KnotWindow::close_window`
(before the window's documents go), and quit in the Quit branch of protected
closure, before the state flush. Tests: `src/app/product/tests/view_state.rs`.
Limits: no positioned open exists, so `file:line` is tested as a position set
after the open; session replacement and quit-then-relaunch have no product
test of their own.

### 3. Documentation 🚧

Deliverables: the view-state memory described in
`docs/architecture/workbench-and-lifecycle.md` (beside window layouts) and
the editor view-state paragraph in `docs/architecture/editor-and-languages.md`;
a decision entry for application-wide keying and record-on-close in
`docs/decisions/workbench-and-lifecycle.md` with its index line in
`docs/decisions.md`; the plan and roadmap item removed.

Review gate: read the doc diff.

**Model:** Sonnet.
