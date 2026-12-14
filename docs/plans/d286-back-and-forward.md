# D286 — Back and forward across files

Status: 🚧 approved, not started. Source: [roadmap D286](../roadmap.md).

## Outcome

Each window keeps a history of the positions jumps left from, across
documents. Back and Forward step through it, reopening files closed since.
Following a link, a search result, a bookmark, an outline entry, or a picker
can always be undone with Back, and Vim's `ctrl-o` and `ctrl-i` step through
the same history.

## Design

- **Native, per window.** The history policy lives in `knot-model` as plain
  data with plain tests; the window owns one and feeds it, like VS Code's
  history service, Zed's nav history, and IntelliJ's document history.
- **Entries.** An entry is an anchored position in an open document. When the
  document closes it becomes URI plus line and column, and Back reopens the
  file there; entries of documents without a file are dropped on close. As in
  Vim, recording drops an earlier entry on the same line, a new jump after
  stepping back appends at the end, and the list keeps at most 100 entries.
  Only editor tabs are recorded.
- **What records.**
  - A focus-moving change of the window's active center tab records the
    position left in the previous editor. Opens with `focus: false` do not
    record.
  - A caret move of more than 10 lines records the position before it, as in
    VS Code and Zed. Moves caused by edits (typing, paste, undo) do not.
  - An explicit jump records the caret before it: native jump commands
    (document start and end, go to line, matching bracket, open link) and
    `setSelection(…, { jump: true })` from packages.
- **Open at a position.** `documents.open(uri, { selection, reveal })` places
  the caret as part of the open, through the native open's existing position
  support, so an open at a position is one jump with no entry at the file's
  start.
- **Commands.** `workbench.back` and `workbench.forward` take an optional
  count. Stepping back from the end first records the current position, so
  Forward returns to it.
- **Keys.** The Knot preset binds `secondary-[` and `secondary-]` to Back and
  Forward, replacing Outdent and Indent there (Tab and Shift-Tab keep them).
  The VS Code preset restores Outdent and Indent on those keys and binds Back
  and Forward to `ctrl--` and `ctrl-shift--` on macOS, `alt-left` and
  `alt-right` elsewhere. The IntelliJ preset keeps the Knot keys and adds
  `cmd-alt-left` and `cmd-alt-right` on macOS, `ctrl-alt-left` and
  `ctrl-alt-right` elsewhere.
- **Vim.** Its `JumpList` goes away: `ctrl-o` and `ctrl-i` invoke the native
  commands with their count, jump motions pass `jump: true`, and `''` stays
  Vim-local.

## Exclusions

- No persistence across restarts.
- No per-pane history; terminals and other non-editor tabs are not recorded.
- No mouse back and forward buttons.

## Deferred

- Whether page up and down should count as large moves; they do under the
  10-line rule. Revisit after use.

## Checkpoints

### 1. History model 🚧

Scope decision: dedupe compares a caller-given key rather than a line, so
the window can key entries by document and line; `JumpEntry` holds an
`Open` anchor or a `Closed` file position.

Deliverables: the per-window position history in `knot-model`: record, step
with a count, same-line dedupe, the limit, the large-move rule as a function
of old and new caret lines, and converting a closed document's entries to URI
positions (dropping fileless ones).

Validation: unit tests for each rule, including stepping back then recording,
and entries whose text was deleted.

Review gate: read the API and tests.

**Implementation context:** add `crates/knot-model/src/workbench/jumps.rs`
next to [recent.rs](../../crates/knot-model/src/workbench/recent.rs), which
holds the recent-tab walk. Port the rules of Vim's
[jumps.ts](../../extensions/@knot/vim/src/jumps.ts). Entries hold anchors
from the buffer's `AnchoredRangeStore` (see
[core and buffers](../architecture/core-and-buffers.md)); keep the type
generic over the entry, or take a line-of callback, so tests need no buffer.

**Model:** Opus — anchor lifetime across close and reopen.

### 2. Tab switches and native Back and Forward

Deliverables: the window owns a history and records focus-moving tab
switches; `workbench.back` and `workbench.forward` with a count, reopening
closed files at their line and column; the workbench architecture reference
describes it.

Validation: product tests for switching tabs, an unfocused open, Back into a
closed file, Forward after Back, and a count.

Review gate: in the running app, switch tabs, close one, then run Back and
Forward from the palette.

**Implementation context:** tab activation goes through
`KnotWindow::activate_tab` in [product.rs](../../src/app/product.rs); the
native open with a position is `open_document_at` in
[operations.rs](../../src/app/product/operations.rs). Declare the commands
in [declarations.rs](../../src/app/commands/declarations.rs). Document close
is the hook that converts entries.

**Model:** Opus — lifecycle across close, reopen, and async opens.

### 3. Large caret moves and native jump commands

Deliverables: the editor records caret moves over 10 lines that no edit
caused, and the native jump commands record; the editor architecture
reference describes it.

Validation: product tests for a large move, a small move, an edit or paste
over 10 lines, and each jump command.

Review gate: in the running app, `cmd-end`, Go to Line, and a click far
down, then Back after each.

**Implementation context:** caret moves pass through the editor in
[editor.rs](../../src/app/editor.rs) and
[editor/editing.rs](../../crates/knot-model/src/editor/editing.rs); jump
commands are named in
[editor/commands.rs](../../crates/knot-model/src/editor/commands.rs).

**Model:** Sonnet.

### 4. Preset bindings

Deliverables: the bindings of the Design section in the three presets.

Validation: keymap tests for each preset on macOS and other platforms.

Review gate: `cmd-[` and `cmd-]` step Back and Forward; switching to the VS
Code preset makes them Outdent and Indent and `ctrl--` Back.

**Implementation context:** the Knot preset is
[presets.rs](../../src/app/commands/keymaps/presets.rs) with tests in
[keymaps/tests.rs](../../src/app/commands/keymaps/tests.rs); the derived
presets are [vscode.ts](../../extensions/@knot/keymaps/src/vscode.ts) and
[intellij.ts](../../extensions/@knot/keymaps/src/intellij.ts).

**Model:** Sonnet.

### 5. Jump API

Deliverables: `jump` on `SetSelectionOptions` and `selection` and `reveal` on
`OpenDocumentOptions`, documented in `knot.d.ts`.

Validation: product API tests that a `jump` selection records and a plain one
under 10 lines does not, and that an open at a position records one entry
and places the caret.

Review gate: a `post-init.js` Try: command that opens a file at a position
with a jump, then Back.

**Implementation context:** [knot.d.ts](../../crates/knot-host/src/js/knot.d.ts)
(`SetSelectionOptions`, `OpenDocumentOptions`); handlers `editor_set_selection`
and `open_document` in
[handlers.rs](../../src/app/extensions/host/handlers.rs). The native open
takes a line and column: add a byte-offset selection resolved after load.
Tests beside [editor_api.rs](../../src/app/product/tests/editor_api.rs).

**Model:** Sonnet.

### 6. Bundled packages jump

Deliverables: bookmarks, outline, find, search, search everywhere, vcs, and
diff open at a position and pass `jump: true` where they move the caret to a
target; previews opened without focus stay unrecorded.

Validation: the packages' existing tests pass; add one where a package has
tests around its open helper.

Review gate: follow a search result, a bookmark, and an outline entry, then
Back after each.

**Implementation context:** the `documents.open` then `setSelection` pairs in
[bookmarks](../../extensions/@knot/bookmarks/src/extension.ts),
[outline](../../extensions/@knot/outline/src/extension.ts),
[find](../../extensions/@knot/find/src/extension.ts),
[resultsTab.ts](../../extensions/@knot/search/src/resultsTab.ts),
[searchEverywhere.ts](../../extensions/@knot/search-everywhere/src/searchEverywhere.ts),
[vcs](../../extensions/@knot/vcs/src/extension.ts), and
[diff](../../extensions/@knot/diff/src/extension.ts).

**Model:** Sonnet.

### 7. Vim on the native history

Deliverables: `ctrl-o` and `ctrl-i` invoke the native commands with their
count; jump motions and `jumpToFile` record through the API; `JumpList` and
its tests are removed; the validated choices move into
[workbench decisions](../decisions/workbench-and-lifecycle.md) and the
[bundled Vim decision](../decisions/bundled-packages.md#bundled-vim-mode).

Validation: Vim key tests; a product test that `G` then `ctrl-o` returns.

Review gate: `G`, `/foo`, `gf` into another file, then `ctrl-o` repeatedly
crosses back and `ctrl-i` forward.

**Implementation context:** [normal.ts](../../extensions/@knot/vim/src/normal.ts)
(`recordJump`, the `jump` case, `linesOf`),
[jumps.ts](../../extensions/@knot/vim/src/jumps.ts),
[extension.ts](../../extensions/@knot/vim/src/extension.ts) (`jumpToFile`),
[keys.ts](../../extensions/@knot/vim/src/keys.ts).

**Model:** Sonnet.
