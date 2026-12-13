# D235 — Move hunks between diff sides

Source: [roadmap D235](../roadmap.md). Docs:
[the diff package](../architecture/version-control.md#the-diff-package),
[composite views](../architecture/workbench-and-lifecycle.md#composite-views),
[decision](../decisions/workbench-and-lifecycle.md#composite-views-and-the-diff-package).

## Outcome

In any diff tab, the hunk at the caret (or a clicked hunk) can be copied from
one side to the other, into whichever side is an editable document, as one
undoable edit that the diff then refreshes. It works from the palette, keys,
Vim, the tab toolbar, and arrow buttons on the strip between the sides. Git
staging gets keybindings along the way.

## Design

- **Commands.** `diff.applyToRight` (Apply Hunk to Right) and
  `diff.applyToLeft` (Apply Hunk to Left) replace the target side's lines of
  one hunk with the source side's lines. The hunk is the one at the focused
  editor's caret, on either side (the modified one inline), or the one named by
  `{ side, line }` arguments (from a strip button). Unavailable when the target
  is a read-only snapshot or the caret is on no hunk. One `applyEdits` at the
  diffed revision (`ifRevision`), restoring a missing final newline exactly, as
  `vcs.discardHunk` does; the edit's own notification rediffs.
- **Edit computation** is a pure function in `@knot/diff/src/hunks.ts`
  (hunk + both texts → one edit), so a later merge view (D219) can reuse it.
- **Tab toolbar.** Apply Left / Apply Right buttons next to Previous/Next
  Difference, in both layouts, each disabled when its target is a snapshot.
  No per-hunk zone toolbar in the diff package (vcs keeps its own).
- **Strip buttons (native).** `CompositeConnectorLink` gains optional
  `actions`: each an icon, a command with arguments, a tooltip, and the edge
  it sits at (`first` or `second`). Click safety comes first:
  - a link's buttons show only while the pointer is over that link's band
    (or its button), never on every hunk at once;
  - each button has a hit target of at least 20 px, sits at the band's top,
    and the strip is as wide as two of them need;
  - a click needs press and release on the same button; a drag or scroll that
    starts on one does nothing;
  - a zero-height band (pure insertion or removal) keeps a full-size target at
    its boundary.
  The diff package adds, per hunk, only the arrows whose target is editable.
- **Keys.** In `diff` editors: Ctrl+Alt+Shift+Right / Left. Vim normal mode in
  `diff` editors: `dp` puts the hunk from the focused side into the other, `do`
  obtains it from the other side (relative to focus, as in Vim).
- **Staging keys** (`mod` = Cmd on macOS, Ctrl elsewhere):
  - `vcs.stageFile` / `vcs.unstageFile`: mod+Alt+A / mod+Alt+Shift+A, in
    editors (the focused file, or a diff's file) and in the Changes tree on the
    selected file (through `selectedTreeItem`).
  - `vcs.discardHunk`: mod+Alt+Z.
  - `git.stageHunk` / `git.unstageHunk`: Cmd+Y / Cmd+Shift+Y on macOS,
    Ctrl+Alt+Y / Ctrl+Alt+Shift+Y elsewhere (Ctrl+Y is Redo there). As in Zed,
    the key moves the caret to the next hunk after staging; the toolbar
    buttons do not.

## Exclusions

- IntelliJ's "append" variant (copy and paste covers it).
- Apply all hunks / all non-conflicting hunks.
- Strip buttons in the inline layout (there is no strip; toolbar, keys, and Vim
  cover it).

## Checkpoints

### 1. Apply commands and toolbar ✅

Deliverables: the hunk-edit function, `diff.applyToRight` /
`diff.applyToLeft` with caret and `{ side, line }` targets, the two toolbar
buttons (both layouts), and their icons.

Validation: unit tests in `extensions/@knot/diff/test/hunks.test.ts` for the
edit (insertion, removal, replacement, missing final newline at either end);
integration tests in `crates/knot-ext-vcs/tests/vcs/compare.rs` (Compare with
Saved: apply to right edits the document, one undo restores it, the diff
refreshes; apply to left is unavailable on the snapshot; caret from either
side; a stale revision is rejected).

Review gate: open Compare with Saved on an edited file, apply hunks from the
toolbar and the palette in both layouts, undo.

**Implementation context:** commands, toolbar, and keymaps live in
`extensions/@knot/diff/src/extension.ts` (mirror `diff.nextHunk`, which finds
the focused side and its hunks) and `src/toolbar.ts` (+ `test/toolbar.test.ts`);
mirror `discardEdit` and `discardHunk` in `extensions/@knot/vcs/src/extension.ts`
for the edit and revision check. Icons through `icons.define`.

**Model:** Sonnet.

### 2. Keys and Vim ✅

Deliverables: Ctrl+Alt+Shift+Right / Left in the `diff` context; Vim `dp` and
`do` running the apply commands with the direction resolved from the focused
side.

Validation: keymap test for the bindings; Vim parser tests in
`extensions/@knot/vim/test/keys.test.ts` for `dp`/`do` (and that `d` +
motion still parses); an integration test that `dp` and `do` edit the right
side.

Review gate: both keys and `dp`/`do` in a Compare with Saved tab.

**Implementation context:** bindings next to `alt-f5` in
`extensions/@knot/diff/src/extension.ts`. Vim: add a command kind in
`extensions/@knot/vim/src/keys.ts` beside `change` (`]c`/`[c`), and dispatch it
where `change` runs the diff command; the apply commands take a
`{ toward: "focused" | "other" }` argument that overrides their fixed direction,
so Vim needs no side logic (it runs `diff.applyToRight` with it).

**Model:** Sonnet.

### 3. Strip buttons ✅

Deliverables: `actions` on `CompositeConnectorLink` (protocol, `knot.d.ts`,
`ConnectorSpec`), painted and hit-tested by `ConnectorView` with the
click-safety rules above; the diff package sends per-hunk arrows for editable
targets.

Validation: Rust tests for the spec conversion and for hit testing (hover
reveals only the hovered link's buttons, hit target size, press/release on the
same button, zero-height band); integration test that a clicked link action
runs its command with its arguments.

Review gate: hover and click arrows in Compare with Saved and a Git diff; try
to misclick while scrolling and moving across the strip.

**Implementation context:** `src/app/view_layout.rs` (`ConnectorSpec`,
`ConnectorLink`, `CONNECTOR_WIDTH`, `ConnectorView` render and painting);
the link type in `crates/knot-protocol` and
`crates/knot-host/src/js/knot.d.ts` (`CompositeConnectorLink`); the diff side
in `connectorLinks` of `extensions/@knot/diff/src/hunks.ts`. Mirror how
toolbar controls dispatch a command with arguments.

**Model:** Opus — new native interaction on a shared surface, with hover and
click-safety state.

Done: see [composite views](../architecture/workbench-and-lifecycle.md#composite-views).
Settled in review: 24 px buttons with a 32 px hit area, 8 px from the edges
(strip 72 px); a link's only button sits in the middle of the strip.

### 4. Staging keys 🚧

Deliverables: the staging and discard bindings above, including the Changes
tree binding on the selected file and Stage/Unstage Hunk moving to the next
hunk when run from the key.

Scope decision: the hunk keys run new backend-neutral `vcs.stageHunk` /
`vcs.unstageHunk` (vcs knows the file and repository, git does not), which
invoke the backend's hunk action and then move on; `git.stageHunk` is
unchanged. A group action's `role` (`stage`/`unstage`) lets the tree key find
the backend's action.

Validation: integration tests in `crates/knot-ext-vcs/tests/vcs/staging.rs`
and `changes.rs` (key stages the focused file; the tree key stages the
selected file; stage-hunk key stages and moves the caret).

Review gate: in a Git repo, stage and unstage files from an editor, a diff, and
the Changes tree, and walk a file with Cmd+Y.

**Implementation context:** `extensions/@knot/vcs/src/extension.ts`
(`STAGE_FILE`, `UNSTAGE_FILE`, `DISCARD_HUNK`, keymaps near `alt-f5`),
`extensions/@knot/git/src/staging.ts` (`git.stageHunk`; the "and next" step
can be an argument the key binding passes), and the Changes tree in
`extensions/@knot/vcs/src` reading `selectedTreeItem`.

**Model:** Sonnet.
