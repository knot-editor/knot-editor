# Drag tree rows to other apps

Status: 🚧 planned. Roadmap item [D205](../roadmap.md).

## Goal

Dragging an explorer file or folder out of the window hands it to Finder, a
mail client, or any other application that accepts files. Coming back into the
window resumes the ordinary row drag.

## Design

- **gpui starts the native drag.** `external_drag_payload`, chained after
  `on_drag`, resolves the file when the pointer leaves the window with the
  button held. gpui then suspends the row drag, restores it when the pointer
  re-enters the source window, and drops it when the native session ends. Knot
  needs no native code.
- **Every `draggable` row whose `resource` is a `file:` URI** can leave the
  window, with no new API field. Today that is the explorer's files and
  folders; its roots are not draggable. Other rows keep dragging only within
  Knot.
- **Copy only.** gpui offers other applications only a copy on macOS, which
  also leaves the source intact, as the explorer does for incoming files.
- **Another Knot window** receives an ordinary file drop: its explorer copies
  the file, its editor area opens it.
- **Platforms.** macOS and Wayland. gpui has no outgoing drag on Windows and
  X11, where a row drag stays within Knot. On Wayland gpui also offers a move,
  so the receiving application may choose one.

Known limit: Knot receives no modifier changes while the system owns the drag,
so after leaving and re-entering, a drop on a row uses Option as it was when the
pointer left.

## Exclusions

- Moving files out, which needs a gpui change.
- Dragging tabs to other applications.
- Dropping rows on a terminal of the same window.
- Dragging several rows, which waits for multi-select (D177).

## Checkpoint 1: Rows leave the window as files

- A dragged row with a `file:` resource offers its path and whether it is a
  folder; rows without one offer nothing.
- Update the tree drag contract in `views.d.ts` and the docs: "Dragging rows" in
  `docs/extension-api/ui.md`, the drag paragraph in
  `docs/architecture/semantic-ui.md`, and the tree drag rationale in
  `docs/decisions/semantic-ui.md` with its index line. Include the copy-only
  choice, the platforms, and the Option limit.
- Remove D205 from the roadmap and delete this plan once the review passes.

**Implementation context**

- `src/app/tree_view/drag.rs`: `TreeDrag` keeps only the resource's URI; it also
  needs the `TreeResourceKind`. Chain `external_drag_payload::<TreeDrag>` after
  `row.on_drag` in `row_hooks`, returning
  `ExternalDragPayload::Files(FileDragPaths::new([(path, is_folder)]))`. Keep
  `TreeDrag::resource()` for the editor-area drop in `src/app/product/render.rs`.
- Convert the URI with `ResourceUri::parse` and `as_url().to_file_path()`, as
  `crates/knot-cli/src/main.rs` does.
- `end_drag` runs when the drag label is released. gpui keeps the label while the
  drag is suspended, so check that hover and edge scrolling still clear when
  the pointer leaves.

**Validation**

Extend `DragFixture` in `src/app/tree_view/tests.rs`. gpui's test window has
`set_start_external_drag_result` and `external_drag_files`, and
`FileDropEvent` simulates re-entry and the end of the session:

- a file row and a folder row that leave the window offer the right path and
  folder flag;
- a row without a resource, or with one that is not `file:`, offers nothing and
  its drag continues;
- leaving and re-entering, then dropping on a folder row, runs `drop`, not
  `dropFiles`;
- ending the session outside leaves no active drag, hover, or edge scrolling.

Run `just check`.

**Review gate**

In the running app, drag from the explorer:

1. a file and a folder to Finder: both are copied, and the originals stay;
2. a file out of the window and back onto a folder row: it moves, and the drag
   image looks right;
3. a file to a second Knot window's editor area: it opens there.

**Model:** Sonnet. A small change on an existing gpui hook, with tests to mirror.
