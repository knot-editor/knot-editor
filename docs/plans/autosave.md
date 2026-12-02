# Autosave

Documents save themselves when you move focus away from them, when a Knot
window loses focus, and after 15 seconds of inactivity. Committing or
otherwise changing the repository through the Git package saves first. Explicit
Save keeps working as it does today.

Context: [documents and persistence](../architecture/documents-and-persistence.md#saving),
[version control](../architecture/version-control.md),
[D115](../roadmap.md) for before-save hooks.

## Design

### Triggers and settings

Three `files.autoSave.*` settings, resolved for each document like the other
`files.*` settings:

| Setting | Default | Saves |
|---|---|---|
| `files.autoSave.onFocusChange` | `true` | A document whose editor loses Knot-side focus to another tab, pane, tool window, or editor (including the other side of a diff) |
| `files.autoSave.onWindowChange` | `true` | Every unsaved document in the application when a Knot window stops being active |
| `files.autoSave.afterDelay` | `15000` | A document that has gone this many milliseconds without an edit; `0` disables it |

Transient overlays (the command palette, pickers, the find bar, popovers) are
not a focus change: opening them never saves.

The delay is one trailing debounce per document, restarted by each commit and
skipped while a save of the document is in flight.

### What an automatic save does

An automatic save writes the buffer as it is:

- No cleanup: `files.trimTrailingWhitespace` and `files.insertFinalNewline`
  apply only to explicit saves, so autosave never edits what the user is typing
  or adds undo steps they did not make.
- No prompts and no notices. It skips untitled documents, read-only models,
  and documents marked changed on disk. A version conflict found while writing
  leaves the document as it is, and a write failure goes to the log only. The
  tab keeps its unsaved marker; the next trigger retries, and an explicit Save
  reports the real error through the usual prompts.
- The tab's unsaved marker stays as it is today.

The reason (explicit or automatic) stays internal: no extension can hook a
save yet. [D115](../roadmap.md) exposes it when before-save hooks land.

### Saving before Git actions

The Git package runs `file.save-all` before commit, checkout, pull, push, and
stash. It does not before discard, which throws the edits away, or before
staging, which already stages editor text. There is no setting: like
IntelliJ, repository actions always see saved files. Background `git status`
runs never save.

`file.save-all` is an explicit save, so it runs the cleanup for each document
it saves, through the focused editor showing the document when there is one
(keeping that editor's cursor line) and trimming every line otherwise.

### Rejected

- Saving before any process spawn: the Git package polls `git status`, so it
  would save constantly.
- A single `files.autoSave` enum, as in VS Code and Zed: the triggers are
  independent.
- Cleanup on automatic saves: trimming as the user switches focus removes
  indentation they just typed, as IntelliJ does.
- A notice on automatic write failure: repeated focus changes would repeat it,
  and recovery already keeps the text.

### Excluded and deferred

- Exposing the save reason to extensions, and saving actions that run only on
  explicit save, belong to D115.
- Hiding the unsaved marker while autosave is on.
- Cmd-S in a diff view is a separate fix, done before this plan.

## Checkpoints

### 1. Automatic save path and the delay trigger

Deliverables:

- ✅ The three settings, declared with their defaults and documented in the
  settings typings.
- ✅ An automatic save of one document: skips the documents above, writes
  without cleanup or prompts, logs failures, and leaves a conflicting document
  untouched.
- ✅ The `afterDelay` debounce per document.

Validation: model tests for the skip rules; product tests that an idle dirty
document saves after the delay without cleanup, that an edit restarts the
delay, that `0` disables it, that untitled, read-only, and changed-on-disk
documents stay dirty, and that a failing write leaves the document dirty with
no notice.

Implementation context:

- Settings: constants and declarations beside `FILES_AUTO_RELOAD` in
  `crates/knot-model/src/settings.rs` (declaration near line 440); typings in
  `crates/knot-host/src/js/knot.d.ts` next to `files.autoReload`.
- Save path: `save_document` in `src/app/product/operations.rs` already
  saves without a dialog, cleanup, or prompts; build the automatic save on it,
  adding the skip checks (`DocumentState::Untitled`, the model's read-only
  flag, `external_change()`) and logging instead of returning failures.
- Debounce: mirror the per-document trailing debounce of `src/app/recovery.rs`
  (the timer loop near line 639), which already observes every document
  commit.
- Docs: the Saving section of `docs/architecture/documents-and-persistence.md`.

Review gate: the user tries the delay in the app through `Try:` commands.

### 2. Focus and window triggers

Deliverables:

- `onFocusChange`: when Knot-side focus leaves an editor for another tab,
  pane, tool window, or editor, the editor's document saves automatically.
  Overlays do not count.
- `onWindowChange`: when a Knot window stops being active, every dirty
  document saves automatically.

Validation: product tests for switching tabs, panes, a tool window, a terminal,
and diff sides; opening the palette and a picker does not save; deactivating
the window saves documents shown in other windows too; each setting off
disables its trigger.

Implementation context:

- Focus: Knot-side focus in `src/app/workbench.rs` (`focused_editor`, the
  `ViewFocusChanged` subscription near line 606) and
  `KnotWindow::focus_pane_surface` in `src/app/product.rs`; compare the
  focused editor before and after, ignoring transient-slot and popover focus
  (`src/app/product/key_routing.rs` distinguishes them).
- Window: the `observe_window_activation` callback in
  `KnotWindow::observe_extension_host` (`src/app/product.rs` near line 1061),
  on the inactive edge.
- Docs: the Saving section of `docs/architecture/documents-and-persistence.md`.

Review gate: the user tries switching focus and windows in the app.

### 3. Save before Git actions, with cleanup in Save All

Deliverables:

- `file.save-all` runs the save cleanup for each document it saves, as
  described above.
- The Git package awaits `file.save-all` before commit, checkout, pull, push,
  and stash, and stops the action when saving fails.

Validation: product tests that Save All trims and adds the final newline, and
keeps the focused editor's cursor line; Git package tests that a commit and a
checkout see saved text and that a failed save stops them.

Implementation context:

- Save All: `save_all` in `src/app/product/operations.rs`; the cleanup is
  `Editor::clean_up_for_save`, which `src/app/product/save.rs` (near line 176)
  calls through the target's editor view. A document with no editor needs the
  model-level cleanup without a cursor exception.
- Git: the actions in `extensions/@knot/git/src/menu.ts` (checkout, pull,
  push, stash) and the commit in `extensions/@knot/vcs/src/commit.ts`; the vim
  package already calls `commands.invoke("file.save-all")` as an example.
- Docs: `docs/architecture/version-control.md` and the Saving section of
  `docs/architecture/documents-and-persistence.md`.

Review gate: the user commits and checks out with unsaved edits in the app.
