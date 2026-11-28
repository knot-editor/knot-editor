# D174 — Show Difference for files changed on disk

Source: [roadmap D174](../roadmap.md). Related:
[detecting external changes](../architecture/documents-and-persistence.md#detecting-external-changes),
[the diff package](../architecture/version-control.md#the-diff-package),
[showing changes](../architecture/version-control.md#showing-changes).

## Outcome

When a file changes outside Knot, the Reload or Keep prompt also offers Show
Difference. It opens a diff of the file on disk against the document, and the
document side stays editable. The save-conflict prompt (Reload, Save As…,
Cancel) offers the same button. A palette command, Compare with Saved, opens
the same diff for any document that has a file.

## Design

- **`@knot/diff` owns the comparison.** It registers `diff.compareWithSaved`
  ("Compare with Saved"), available for an editor whose document has a file.
  The command reads the file with `files.readText` and opens a diff through
  its own `open`. The original side is a read-only snapshot labeled "On Disk"
  in the document's language. The modified side is the document. The caret
  starts on the editor's caret line. If the texts are equal, a "No differences
  from the file on disk." notice replaces the tab. Each document keeps at most
  one such diff, as `vcs.showChanges` does: a second request closes the open
  diff and opens a new one.
- **The snapshot is read once.** It does not follow later disk changes.
  Running the command again replaces the diff.
- **Native prompts run the command by ID.** A constant for
  `diff.compareWithSaved`, like the bundled-package command constants in
  `src/app/commands/keymaps/presets.rs`, names the command. Both prompts add a
  Show Difference button only while the command catalog resolves that
  command. The button dispatches the command to the document's tab as a
  captured target. The `knot` library still does not depend on any
  `knot-ext-*` crate.
- **Show Difference re-arms the external-change prompt.** Clearing the
  document's `asked` flag brings Reload or Keep back the next time the
  document's own tab is focused, for example after the diff closes. While the
  diff is focused, no prompt appears, since the focused tab is a composite.
- **In the save-conflict prompt, Show Difference cancels the save** (the
  command completes `Cancelled`) and opens the diff.

## Exclusions

- No Reload or Keep actions on the diff tab.
- No live refresh of the disk snapshot.
- No change to the conflict prompt's other choices.
- The prompt stays native; no extension prompt API is added.

## Deferred

None.

## Checkpoint 1 — Compare with Saved ✅

Implemented; the review gate is pending.

Deliverables: `diff.compareWithSaved` in `@knot/diff`, available from the
palette, as designed above. Docs: describe the command in
[the diff package](../architecture/version-control.md#the-diff-package).

Validation: product tests through the launched package, alongside the existing
`@knot/diff` tests. They cover: a dirty document against a changed file opens
a tab whose original side holds the file's text and whose modified side is the
document; equal texts raise the notice and open no tab; a second invocation
replaces the first diff; and an untitled document reports the command
unavailable.

Review gate: run Compare with Saved on a file with unsaved edits and confirm
the diff and its labels.

**Implementation context**

- `extensions/@knot/diff/src/extension.ts`: register the command next to
  `diff.toggleLayout` and `diff.nextHunk` (around line 438). The command calls
  the package's own open path rather than its contract client. Mirror
  `showChanges` in `extensions/@knot/vcs/src/extension.ts` (around line 603)
  for the caret line, the equal-text notice, and the one-diff-per-document
  replacement. Close the diff when its document closes, as the contract's
  owner tracking already does.
- Read the text with `files.readText(resourceUri)`. Compare with the native
  `diff` the package already uses, against the buffer.
- Tests: `crates/knot-ext-vcs/tests/vcs/compare.rs` launches `@knot/diff` in a
  `TestProduct`. Add the cases there or in a sibling module.

## Checkpoint 2 — Show Difference in the prompts

Deliverables: the Show Difference button in the external-change prompt (with
re-arming) and in the save-conflict prompt (cancelling the save), shown only
while the command is registered. Docs: update
[detecting external changes](../architecture/documents-and-persistence.md#detecting-external-changes)
and the Save As conflict paragraph above it.

Validation: product tests in `src/app/product/tests/document_watch.rs` and the
save-conflict tests. A probe package registers `diff.compareWithSaved` and
records its invocation and target, since the `knot` library cannot load
`@knot/diff`. The tests cover:

- Without the command, the buttons are absent and the existing answers keep
  their indices.
- Show Difference dispatches the command to the document's tab, and the prompt
  returns when the document tab is focused again.
- After Show Difference, Reload and Keep still behave as before.
- In the save conflict, Show Difference completes the save `Cancelled` and
  dispatches the command.

Add a `knot-ext-vcs` product test that runs the real flow end to end: a
changed-on-disk prompt answered Show Difference opens the diff tab.

Review gate: change a dirty file outside Knot, choose Show Difference, close
the diff, and see the prompt again. Do the same through a save conflict. Use
`Try:` commands in `post-init.js`.

**Implementation context**

- `src/app/product/document_watch.rs`: `prompt_external_change` builds the
  buttons. Map answers by the button list actually shown, not by fixed indices.
- `src/app/product/save.rs`: `prompt_for_save_conflict` (around line 255).
- Re-arm: add a `KnotDocuments`/model method beside `take_prompt` in
  `crates/knot-model/src/documents.rs` that resets `asked` for a document
  still marked `Changed`, and test it there.
- Availability: `CommandCatalog::resolve` in
  `crates/knot-model/src/commands/catalog.rs`. Dispatch: build a
  `ProductCommandTarget` for the tab and call `dispatch_to_captured_target`
  (`src/app/commands/dispatch.rs`), as `src/app/extensions/host.rs` does.
- The command-name constant goes with the others in
  `src/app/commands/keymaps/presets.rs` (or a shared bundled-commands spot if
  that reads better), and joins `BUNDLED_PACKAGE_COMMANDS`, which tests check
  against the bundled packages.
