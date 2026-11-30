# D240 — Diff view that works for reviewing changes

Source: [roadmap D240](../roadmap.md). Related:
[version control: the diff package](../architecture/version-control.md#the-diff-package),
[hunk popup](../architecture/version-control.md#hunk-popup),
[changes view](../architecture/version-control.md#changes-view),
[editor folds](../architecture/editor-and-languages.md),
[composite views and the diff package](../decisions/workbench-and-lifecycle.md#composite-views-and-the-diff-package).

## Outcome

A file's changes are read and acted on in one diff tab that never flashes:
it opens at the top, both sides wrap, highlight, and scroll alike, unchanged
stretches collapse to a row that reveals 20 lines up or down or everything,
and the hunk at the caret offers the same toolbar as the gutter popup (stage,
unstage, revert, copy, navigate). The tab is titled `Diff: file.foo`, each
side says what it shows, and the tab's toolbar carries file-level actions
(stage or unstage the file, revert it, open it) and the hunk position.

## Design

### One diff per file

Comparing is "this file against another version", not "this group's sides".
As in Zed, a file has one diff tab: HEAD ↔ Working Copy, the view
Compare with Last Commit already opens, with staged hunks dimmed through the
diff's `staged` text. The Changes view opens that tab from any group; staging
or unstaging only refreshes the `staged` text, so the tab keeps its place,
caret, and scroll. A file with no working copy (deleted) shows an empty
read-only modified side; an untracked file shows an empty "Empty" original.
Compare with Saved stays its own diff, as it compares something else.

### Titles and side headers

The diff contract's `open` takes a `title`; callers pass `Diff: <file name>`.
Each side's label shows in a header above its editor, and inline shows one
header `original ↔ modified`. The tab tooltip has the path and both labels.

### Hunk toolbar in the diff

The diff's modified editor is a view of the working document, which
`@knot/vcs` already follows, so its hunks are the gutter's hunks. In a diff,
`@knot/vcs` shows the hunk popup's toolbar for the hunk at the caret as a
toolbar-only zone above it (the diff already shows the original lines), and
moves it as the caret moves between hunks; clicking a hunk band puts the caret
there. The buttons and commands are the popup's: the badge, Previous/Next,
the backend's Stage/Unstage, Revert, Copy. One hunk UI, two placements.

### Diff toolbar

The tab's toolbar, designed like the other tab toolbars with labels and
tooltips where they fit: Previous/Next difference with a `2 / 5` position,
Collapse Unchanged, Layout, then actions the opener supplies through `open`
(for `@knot/vcs`: Stage File or Unstage File, Revert File, Open File). Next
and previous keep the plain up and down arrows.

### Hidden folds (native)

`editor.fold(range, { hidden: true })` hides every line of the range and
shows one native row `⋯ N hidden lines` with reveal-above
(`arrow-up-from-line`), reveal-below (`arrow-down-from-line`), and a click on
the label revealing all (`unfold-vertical`); a fold at the start of the text
offers only reveal-below, one at the end only reveal-above. Revealing shrinks
the fold by `editor.foldRevealLines` lines (default 20) from that end. Ordinary
fold rules apply otherwise (the caret never rests inside; putting it there
expands). A new editor-handle event, `onDidChangeFolds`, reports the view's
folds after any change, so a package can mirror them.

### Collapsing unchanged runs

With `diff.collapseUnchanged` (default on) a diff opens with every unchanged
run longer than `2 × diff.contextLines + 3` (context default 3) hidden, keeping
the context lines around hunks. Both sides hide matching runs, which have the
same length, so rows stay aligned; `@knot/diff` mirrors each side's fold
changes onto the other. A rediff does not refold: folds follow edits, and the
package only expands folds a new hunk overlaps. The toolbar's Collapse
Unchanged toggles an open diff, collapsing afresh or expanding all.

## Exclusions and deferred

- Hover-revealed hunk controls, and acting on hunks of a diff whose modified
  side is not the working document (Compare with Saved: D235).
- A multi-file diff (D232) and crossing files with Next (D234).
- Dragging a hidden row's edges to reveal line by line.

## Checkpoints

### 1. New files open at the top

Implemented ✅; the review gate is pending.

- Opening a diff aligns the original to the modified side, so a file that
  starts with an insertion (an untracked file) opens at the top of both.

**Validation:** model or composite test of the initial alignment over a
leading insertion.
**Review gate:** open an untracked file's diff from the Changes view.

**Implementation context:** `src/app/composite_view.rs` `sync_scroll` and
link setup (`synced: [NAN; 2]` makes the first editor lead);
`crates/knot-model/src/diff.rs` `map_line`.

### 2. Snapshot sides get the file's language

- Snapshot sides from version control carry the file's language, so
  language-scoped settings (soft wrap) and highlighting match the document.

**Validation:** `@knot/vcs` test that Changes-view snapshots get the language.
**Review gate:** a Markdown change wraps and highlights on both sides.

**Implementation context:** `extensions/@knot/git/src/compare.ts` sides have
no `language`; `extensions/@knot/vcs/src/changes.ts` `openDiff` can add the
language of the loaded document, as `showChanges` does with
`follow.language`.

### 3. The read-only side scrolls sideways

- The snapshot side scrolls horizontally. The cause is unknown: reproduce it
  in a test first.

**Validation:** an editor or composite test that scrolls a snapshot editor
sideways.
**Review gate:** a long-line change scrolls sideways on both sides.

**Implementation context:** `src/app/editor/layout.rs` (max line width),
`crates/knot-model/src/editor.rs` `scroll_by`, the wheel path in
`src/app/editor/input.rs`, and `src/app/composite_view.rs` `sync_scroll`.

### 4. One diff per file

- The Changes view opens the file's HEAD ↔ Working Copy diff (shared with
  Compare with Last Commit, one per file), staged hunks dimmed; staging or
  unstaging updates it in place. Deleted and untracked files get empty sides.

**Validation:** `@knot/vcs` tests that every group opens the same tab, that
staging keeps the tab and updates `staged`, and deleted/untracked sides.
**Review gate:** stage and unstage a file and an untracked file with its diff
open; the tab never closes or moves.

**Implementation context:** `extensions/@knot/vcs/src/changes.ts`
(`openFileChanges`, `followDiffs`, `moveDiff` go away; `open` is keyed by
group today), `extensions/@knot/vcs/src/extension.ts` `showChanges` (the
follow's `diff`, `staged`). The backend's `compare` may become unused; remove
it if so.

### 5. Titles and side headers

- `Diff: file.foo` titles, path tooltip, a header per side (one inline).

**Validation:** diff package tests for titles and headers per layout.
**Review gate:** both layouts from the Changes view and Compare with Saved.

**Implementation context:** `extensions/@knot/diff/src/extension.ts`
`titleOf`, `layout`, `contract.ts` (`open` takes `title`); headers as a
composite member above each editor (`CompositeLayoutMember` in
`crates/knot-host/src/js/knot.d.ts`; add a native label member if none fits,
in `src/app/composite_view.rs`).

### 6. Hunk toolbar in the diff

- The popup toolbar for the hunk at the caret in a diff's modified editor;
  band clicks select a hunk; all popup actions work there, in both layouts.

**Validation:** `@knot/vcs` tests that a diff editor's caret moves show,
move, and drop the toolbar zone and that Stage Hunk from it updates the
dimming; inline layout ordering with block rows.
**Review gate:** stage, unstage, and revert single hunks from a diff.

**Implementation context:** `extensions/@knot/vcs/src/extension.ts`
`openPopup` and the popup state (one per document today; a diff editor is a
second view of the document), `hunk.ts`; caret through the editor handle's
`onDidChangeSelection`; the diff editors hold the `diff` key context.
`extensions/@knot/git/src/staging.ts` actions keep working on working-file
lines.

### 7. Diff toolbar

- The redesigned tab toolbar with position, labels, tooltips, and the
  opener's file actions (Stage/Unstage File, Revert File, Open File).

**Validation:** diff package tests for the toolbar per state and position
updates; `@knot/vcs` test that the file actions run the backend's commands.
**Review gate:** the toolbar next to other tab toolbars.

**Implementation context:** `toolbar` in `extensions/@knot/diff/src/extension.ts`,
`open` options in `contract.ts`; the backend's file actions as the Changes
view lists them (`extensions/@knot/vcs/src/rows.ts`), `vcs.rollbackFile`.

### 8. Hidden folds in the editor

- The native hidden fold: a `⋯ N hidden lines` row with reveal-above,
  reveal-below, and reveal-all, `editor.foldRevealLines`, native icon
  defaults. Native only, exercised through model and view tests.

**Validation:** model tests for hidden-fold rows, reveal from each end, edge
folds, caret rules; editor view tests for the row's hit targets.
**Review gate:** none of its own; reviewed with checkpoint 9.

**Implementation context:** `crates/knot-model/src/editor/folding.rs`
(`Fold` gets a hidden flag), `editor/wrap.rs` (hidden lines and block rows),
`src/app/editor/paint.rs` and `input.rs` (placeholder painting and hits),
`src/app/editor.rs` `fold`, `src/app/icons.rs` and
`crates/knot-model/src/icons.rs` for the defaults.

### 9. Hidden folds in the extension API

- `fold(range, { hidden: true })` and `onDidChangeFolds`.

**Validation:** engine tests for the option and the event after native and
API changes.
**Review gate:** a `Try:` command that hides ranges in the current editor.

**Implementation context:** `FoldArguments` and `editor_fold` in
`src/app/extensions/host/handlers.rs`; the handle and event in
`crates/knot-host/src/js/bootstrap.ts` and `knot.d.ts`, mirroring
`onDidChangeSelection` / `SelectionWatch` in `src/app/extensions/host.rs`.

### 10. Collapse unchanged

- `diff.collapseUnchanged`, `diff.contextLines`, collapse on open, mirrored
  reveals, toolbar toggle, rediff behavior.

**Validation:** diff package tests for run selection, mirroring between
sides, inline layout, toggle, and a rediff expanding an overlapped fold.
**Review gate:** review a large change with collapsed runs, revealing up and
down on either side.

**Implementation context:** `extensions/@knot/diff/src/hunks.ts` (runs from
hunks), `extension.ts` (open, rediff, toolbar); settings defined beside
`diff.layout`.
