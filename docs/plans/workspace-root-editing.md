# Workspace folders and terminals

A window's folders can be removed and reordered from commands, and a folder
in the Explorer can open a terminal.

- **Remove Folder from Workspace…** picks one of the window's roots and drops
  it.
- **Make Primary Folder…** picks a root and moves it to the front. The
  primary (first) root is the fallback of several surfaces: where a new terminal starts
  when no file has focus, the repository Git and `vcs.ref` use when no editor
  has a file, the folder an untitled document in Vim's command line resolves
  against, and an unnamed project's display name.
- **Open Terminal Here** on a folder row of the Explorer opens a terminal
  starting in that folder. It is not limited to roots.

Context: [workbench and lifecycle](../architecture/workbench-and-lifecycle.md)
(root edits), [extension API: application](../extension-api/application.md)
(`workspaces`, `terminals.open`), [D250](../roadmap.md) for command
availability.

## Design

### Root commands

Both are native commands beside `workspace.add-folder`, in the same File menu
group. Each opens the window's transient picker over the window's roots (name
as the label, the path as detail) and settles on Enter. The picker is flat: no
nested levels, so this does not wait for [git-ui-polish](git-ui-polish.md).

- Every edit replaces the whole root set computed from live foreground state,
  as Add Folder does, so retained roots keep their identity and a project
  follows its window's roots.
- Which root set results from a removal or a move is a plain function in
  `knot-model` over the ordered roots and the chosen one, with plain tests.
- With fewer than two roots the commands run and say there is nothing to do.
  [D250](../roadmap.md) hides them there once the palette knows availability.
- Removing the only root is not offered. Clearing roots is not part of this
  plan.

### Open Terminal Here

A `terminal.new-here` command in `@knot/chrome` next to New Terminal, taking
the folder's `uri`. It opens the terminal in the Terminal tool window, as New
Terminal does, with `cwd` set to that folder. The Explorer's folder rows offer
"Open in Terminal" in their context menu (roots included), through the same
`menuActions` path as New File…; the command is palette-hidden, since it
needs a folder.

A folder that is not a local directory reports the command unavailable.

## Exclusions

- Editing another window's or project's roots, and nested pickers over roots.
- Drag-and-drop reordering of roots in the Explorer.
- Hiding the commands at fewer than two roots: D250.
- Terminals from a file row (a file's folder) or from the editor tab menu.

## Checkpoints

### 1. Remove and reorder roots ✅ (pending review gate)

Deliverables: `workspace.remove-folder` and `workspace.make-primary-folder`,
their File menu entries, and the model function for both edits.

**Implementation context**: `src/app/product/roots.rs` (`add_workspace_root`,
`replace_workspace_roots`, `root_uris`) is where each edit goes, and
`src/app/product/commands.rs:1313` (`add_folder`, `ADD_FOLDER_COMMAND`) is the
command to mirror; menu entry next to `item("Add Folder to Workspace…", …)` in
`src/app/product/launch.rs`. Root choice reuses the transient picker the
window already shows (`begin_folder_picker` in the same module shows what a
transient slot looks like). The edit functions live in `knot-model` with the
workspace root types. Tests mirror `src/app/product/tests/workspaces.rs`
(`add_folder_appends_a_root…`).

Validation: removing a middle, first, and last root; refusing the only root;
moving a root to the front keeps retained root IDs; a project bound to the
window follows both edits; `just check`.

Review gate: `Try:` commands that open a two-folder window and run both
commands; confirm a terminal opened with no file focus starts in the new first
root.

### 2. Open Terminal Here

Deliverables: `terminal.new-here` and the Explorer folder-row menu entry.

**Implementation context**: `extensions/@knot/chrome/src/terminal.ts`
(`open`, `startDirectory`, `registerTerminal`) for the command, with the
folder from the `uri` argument and `files.stat` for the directory check;
`extensions/@knot/explorer/src/rows.ts` (`menuActions`, the `file(...)`
helper for `{ uri }` arguments, and the native command IDs at the top) for
the menu entry. Tests: `extensions/@knot/explorer/test/explorer.test.ts` for
the menu entry on folder and file rows, and the chrome package tests for the
command's `cwd`. Update the `terminals.open` paragraph of
`docs/extension-api/application.md` that describes New Terminal's policy.

Validation: the entry shows on folders (roots included) and not on files, the
command opens the terminal with that `cwd`, and a non-local folder is
unavailable; `just check`.

Review gate: `Try:` commands opening a workspace with a nested folder, then
right-click it and open a terminal.
