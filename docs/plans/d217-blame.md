# D217 — Blame

Status: 🚧 in progress. Source: [roadmap D217](../roadmap.md). Builds on
[version control](../architecture/version-control.md) and
[semantic UI](../architecture/semantic-ui.md).

## Outcome

- The caret line of the focused editor shows, after a short rest, who last
  changed it and when, as end-of-line text: `Author, 3 months ago • summary`.
  Hovering it shows the full hash, author, date, and message. A changed line
  reads "Not committed yet". The `vcs.blame.currentLine` setting (default on)
  turns it off.
- Toggle Blame (`vcs.toggleBlame`) shows a gutter column for the whole file in
  that editor: one entry per run of lines from the same commit, with the same
  hover, until it is toggled off. Each entry's background shades by the
  commit's age, newest the strongest.

## Design

- **Native annotation lane.** A new gutter lane, left of the line numbers,
  that an extension fills per editor with
  `editor.setAnnotations([{ lines: { start, end }, text, color?, background?, hover?, command? }])`;
  `[]` clears. `background` is a color key that fills the run's rows in the
  lane. It exists only while the editor has annotations, as wide as
  the longest text (assumption: capped at 40 cells, clipped beyond). The text
  paints on the run's first line; hover and click cover every line of the run.
  Sets are per caller lifecycle and per editor, anchored like
  [blocks](../extension-api/languages-and-themes.md#show-lines-of-another-buffer)
  so they follow edits, and go away with the view or the lifecycle. This
  extends the [gutter decision](../decisions/editing.md#editor-gutter): the
  lane is native and fixed in order; extensions fill it, they do not define
  lanes.
- **Contract.** The backend gains `blame({ repository, file })`, answering the
  file's HEAD lines as runs `{ start, end, commit }` and the commits
  `{ id, author, email, date, summary, message }`, or null with no baseline.
  Git runs `git blame --porcelain HEAD -- <file>`.
- **Mapping.** `@knot/vcs` caches the blame per document, dropped when the
  baseline is fetched again. A pure function maps HEAD lines to buffer lines
  through the baseline diff hunks the gutter already has: lines outside hunks
  keep their commit, lines inside are uncommitted. No `git` runs on edits.
- **Age colors.** `@knot/vcs` defines five keys `vcs.blame.age1` (newest) to
  `vcs.blame.age5` (oldest), translucent shades of one accent, and buckets each
  commit by its date's rank between the file's newest and oldest commit, as
  IntelliJ does, so a young and an old file both use the whole range.
  Uncommitted lines take `vcs.blame.uncommitted`.
- **Current line.** A view decoration with `endOfLine` virtual text on the
  active editor, following the caret after a rest, as `@knot/word-highlight`
  does. No click action until [D218](../roadmap.md) has a commit view.

## Exclusions

Blame of a past revision or "blame before this commit"
([D288](../roadmap.md)), opening the commit (D218), uncommitted author as "You", and ignore-revs or
whitespace options.

## Checkpoints

### 1. Annotation lane model and API 🚧

The model and protocol for `editor.setAnnotations`, without painting.
Validation: model tests (replace, clear, anchoring through edits that insert,
delete, or consume a run, lifecycle teardown, view close); product API test of
the call and its validation errors.
Review gate: tests only; read the API in `knot.d.ts`.
**Implementation context:** new `crates/knot-model/src/editor/annotations.rs`
beside `decorations.rs` and the blocks in `editor.rs` (`set_blocks`), tests in
`crates/knot-model/src/editor/tests/`; handler `editorSetAnnotations` in
`src/app/extensions/host/handlers.rs` mirroring `editor_set_blocks`, view
entry in `src/app/editor.rs`; `crates/knot-host/src/js/bootstrap.ts` and
`knot.d.ts`; teardown where view decorations are dropped per lifecycle;
`src/app/product/tests/editor_api.rs`.
**Model:** Opus — new anchored per-view state with lifecycle invariants.

### 2. Paint the annotation lane

Lay out and paint the lane, its hover tooltips, and clicks.
Validation: `GutterLayout` tests (lane absent without annotations, width from
the longest text, cap, zoom); view tests for hover cells, click dispatch, and
backgrounds spanning a run's rows, wrapped ones included.
Review gate: a Try: command in post-init.js annotates the open file; check the
lane, tooltip, click, and that text does not shift when it clears.
**Implementation context:** `src/app/editor/gutter.rs` (`GutterLane`,
`GutterLayout`, `gutter_hover_cells`), click handling in
`src/app/editor/input.rs`, painting in `paint.rs`; a native `gutter.annotation`
color key in the native color table.
**Model:** Sonnet.

### 3. Blame contract and Git backend

`blame` in the vcs contract and `@knot/git`.
Validation: git tests over temporary repositories: runs and commits, a file
with no HEAD, a renamed file, CRLF and a missing final newline.
Review gate: tests only.
**Implementation context:** `extensions/@knot/vcs/src/contract.ts` and
`extensions/@knot/git/src/vcs.d.ts`; new `extensions/@knot/git/src/blame.ts`
beside `baseline.ts` (porcelain parse as a pure function), registered in
`main.ts`; `fake.js` gains scripted blame; tests in `crates/knot-ext-vcs/tests`.
**Model:** Sonnet.

### 4. Current-line blame

The blame cache, the hunk mapping, and the end-of-line annotation.
Validation: `extensions/@knot/vcs/test` unit tests of the mapping (added,
modified, removed hunks, edits at the ends) and the relative date; product test
over `fake.js` that the caret line shows the text and the hover, follows the
caret, reads "Not committed yet" after an edit, and clears with the setting off.
Review gate: move through a file in the app; edit a line; turn the setting off.
**Implementation context:** new `extensions/@knot/vcs/src/blame.ts`; cache and
invalidation beside the baseline cache in `extension.ts`; caret following
copied from `extensions/@knot/word-highlight/src/extension.ts`; setting
registered with the other `vcs.*` settings.
**Model:** Sonnet.

### 5. Toggle Blame column

`vcs.toggleBlame` fills the annotation lane for the focused editor and keeps it
in step with edits and baseline refetches; toggled per editor. Entries carry
the age backgrounds.
Validation: unit tests of the age bucketing (one commit, equal dates, spread);
product test over `fake.js`: runs, hover, backgrounds, refresh after an edit
and after `changed`, toggle off, unavailable without a baseline.
Review gate: toggle in the app, check the shading in dark and light themes,
edit, commit, toggle off.
**Implementation context:** `extensions/@knot/vcs/src/blame.ts` and
`extension.ts`; command in the palette and the editor context menu.
**Model:** Sonnet.

### 6. Docs

Move the lasting design into
[version control](../architecture/version-control.md),
[semantic UI](../architecture/semantic-ui.md), the
[extension guide](../extension-api/languages-and-themes.md), and the gutter
decision, then delete this plan.
**Model:** Sonnet.
