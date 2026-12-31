# File drag and drop

Status: 🚧 in progress. Roadmap item [D006](../roadmap.md).

## Goal

Files and folders dragged from Finder or another app do the expected thing
where they land: open in the editor area, paste their paths in a terminal, or
get copied into an explorer folder.

## Design

gpui turns an OS file drag into an internal drag of `ExternalPaths`, so Knot
handles it with the same `on_drag_move` and `on_drop` hooks as `TreeDrag`, and
needs no platform code.

- **Editor area, files.** Same targets and previews as a dragged explorer row:
  tab bar, pane body, split edges, empty center. Files always open in the
  window and pane they were dropped on, even when another window's project
  contains them, because that is what the preview showed. Several files open
  one after another in the same pane, and an edge drop splits once.
- **Editor area, folders.** Each folder goes through launch placement, like
  `knot <dir>`: focus the window that has it as a root, else open a new
  window. The current workspace never changes. In a mixed drop, folders are
  placed and files open at the target. A drop of folders only never splits.
- **Terminal.** A drop anywhere on a terminal's body pastes the paths,
  shell-quoted, separated by spaces, with a trailing space and no Enter, and
  focuses the terminal. This covers center and tool-window terminals. The tab
  bar above a center terminal still opens files. Paths with control characters
  are skipped, since a newline would run a command.
- **Trees.** A contribution opts in with a new `dropFiles` command, separate
  from `drop`, whose source is always a row. Existing `dropTarget` rows accept
  the files, with the same highlight, hover expansion, and edge scrolling.
  The command receives `TreeFileDrop { files: string[], target }`, with `file:`
  URIs.
- **Explorer.** `dropFiles` always copies, into the folder or beside the file
  dropped on, taking a free name ("name copy") on a clash. gpui reports no
  modifiers for OS drags, so there is no Option-to-move.

## Exclusions

- Dragging out of Knot ([D205](../roadmap.md)).
- Dragging explorer rows onto a terminal: they keep opening in the center.
- Adding a dropped folder to the current workspace.
- Drops between rows or on a tree's empty space; a root's row takes them.
- Dropped text, URLs, or images without a file.

## Deferred decisions

- Drops over a web view, whose native child view may take the drag before gpui.
  From the code, `WryWebView` handles drags itself and Knot sets no
  `drag_drop_handler`, so gpui should see the drag leave the window and the page
  receive the drop. The review gate of checkpoint 1 confirms it; if it
  misbehaves, stop and discuss.

## Checkpoints

### 1. Files open in the editor area 🚧

Dropped files preview and open at the pane, tab bar, split, or empty center
under the pointer. The preview clears when the drag leaves the window.

**Implementation context**
- `src/app/product/tab_drag.rs`: generalize `resource_drag_moved` and
  `drop_resource` from `TreeDrag` to a list of URIs. `resource_target_at`
  offers no target on the body of a terminal pane for external files.
- `src/app/product/render.rs`: add `ExternalPaths` hooks beside the `TreeDrag`
  ones. `drag_listener` clears `resource_preview` on `FileDropEvent::Exited`,
  since `on_file_drop_exit` misses exits over an element that covers the root.
- `src/app/product/launch.rs`: reuse `resolve_batch` to normalize paths and
  tell folders apart. Resolve before splitting, then revalidate the target.
  Await each open before the next, as `place_batch` does, because a later open
  supersedes one still loading. Folders are ignored until checkpoint 2.

**Tests:** extend `src/app/product/tests/resource_drop.rs` by dispatching
`FileDropEvent`: one file, several files, an edge drop splitting once, empty
center, a file inside another window's root, exit clearing the preview, and no
target while the palette is open.

**Review gate:** `just check`, then `cargo run`: drop one and several files from
Finder on a pane, an edge, a tab bar, the empty center, and a Markdown preview.

**Model:** Opus; async opens against a target that can disappear.

### 2. Folders open through launch placement

**Implementation context**
- `src/app/product/launch.rs`: pass the folders to `place_batch`, which already
  focuses or creates windows. `knot_model::launch::place` needs no change.
- `src/app/product/tab_drag.rs`: split the resolved items into folders and
  files. Folder placement decides the final focus.

**Tests:** in `resource_drop.rs`: a folder already open is focused, a new one
opens one window, a mixed drop does both, and folders alone never split.

**Review gate:** `just check`, then `cargo run`: drop an open folder, a new
folder, and a folder together with a file.

**Model:** Sonnet; joins two existing paths.

### 3. Paths paste into terminals

**Implementation context**
- `crates/knot-terminal`: a pure function that quotes paths: plain when safe,
  else single quotes on Unix and double quotes on Windows.
- `src/app/terminal/view.rs`: extract the bracketed-paste code of
  `TerminalCommand::Paste` into a helper, and call it from an `ExternalPaths`
  drop on the view's root element. Highlight the body with
  `dropTarget.background` during the drag. A stopped terminal takes no drop.

**Tests:** unit tests for quoting (spaces, quotes, `$`, control characters);
`session_tests.rs` beside the paste test for plain and bracketed bytes, and a
stopped terminal; a product test that a drop on a terminal opens no tab.

**Review gate:** `just check`, then `cargo run`: drop files with spaces and
quotes in their names on a center and a tool-window terminal.

**Model:** Sonnet; small and local.

### 4. Trees accept dropped files

**Implementation context**
- `dropFiles` follows `drop` through `crates/knot-host/src/js/knot/views.d.ts`
  (with the `TreeFileDrop` type), `js/bootstrap/views.ts`,
  `src/app/extensions/host/handlers/views.rs`, and `extensions/semantics.rs`;
  `operations.d.ts` is generated.
- `src/app/tree_view/drag.rs`: `ExternalPaths` hooks in `row_hooks`, sharing
  `drag_hover` and edge scrolling. An external drag has no `TreeDragLabel` to
  release, so call `end_drag` on drop and on `on_file_drop_exit`.
- Update `scripts/extensions/contract.test.ts` and `examples/coverage.js`.

**Tests:** `src/app/tree_view/tests.rs` for target rows, hover expansion, exit,
and a tree without `dropFiles`; `src/app/product/tests/tree_drag.rs` for the
command's arguments.

**Review gate:** `just check`, and review the API in `views.d.ts`.

**Model:** Opus; public API and drag lifecycle.

### 5. Explorer copies dropped files

**Implementation context**
- `extensions/@knot/explorer/src/clipboard.ts`: a `dropFiles` command beside
  `drop`, calling `transfer` with `move: false` for each file in turn. Its
  constant goes in `rows.ts` and its registration in `tree.ts`. A failed file
  is reported and the rest continue.
- Move what lasts into `docs/architecture/` (`semantic-ui.md`,
  `workbench-and-lifecycle.md`, `terminal.md`) and `docs/decisions/`, then
  delete this plan and the roadmap item.

**Tests:** explorer package tests for a folder target, a file target, a name
clash, a dropped folder, a folder dropped into itself, and a partial failure.

**Review gate:** `just check`, then `cargo run`: drop several files and a folder
from Finder on a collapsed folder, a file, and a root.

**Model:** Sonnet; reuses `transfer`.
