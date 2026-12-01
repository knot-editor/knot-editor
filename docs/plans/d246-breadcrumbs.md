# D246 — Breadcrumbs

Source: [roadmap D246](../roadmap.md). Related:
[editor views](../architecture/editor-and-languages.md#editor-views),
[editor bars](../architecture/editor-and-languages.md#editor-bars),
[context menus](../architecture/commands.md#context-menus),
[resource decorations](../architecture/semantic-ui.md#resource-decorations),
[D236 symbols and outline](../roadmap.md).

## Outcome

Every editor of a file shows a strip of breadcrumbs above its text: the
workspace root's name, then each folder, then the file, as in IntelliJ's
navigation bar. Clicking a segment opens a dropdown anchored under it that
lists that folder's entries, or the file's siblings for the file segment. A
folder entry opens a nested dropdown beside it, as IntelliJ and Xcode do, and
a file entry opens the file. Alt+Home, IntelliJ's Jump to Navigation Bar,
does the same from the keyboard without touching the mouse.

## Comparison

| Editor | Placement | Path segments | Symbols |
|---|---|---|---|
| IntelliJ | Navigation bar per window (status bar or toolbar); separate editor breadcrumbs | Popup list of the folder; folders open nested popups; typing filters; Alt+Home | Editor breadcrumbs only |
| VS Code | Strip per editor under the tabs | Anchored dropdown with an expandable tree; typing filters; Ctrl+Shift+. | After the file |
| Xcode | Jump bar per editor | Menu of siblings with submenus | After the file |
| Zed | Toolbar per editor | Not interactive | Opens the outline picker |
| Neovim (dropbar.nvim) | winbar | Dropdown menus per segment | After the file |
| Emacs | `breadcrumb-mode` header line; `dired-jump` | dired on the file's folder | imenu |
| Helix, Sublime | None | File picker at the buffer's folder (Helix) | – |

Knot takes the per-editor placement of VS Code and Xcode and IntelliJ's
nested popup lists and keyboard entry.

## Design

- **Per editor, native.** `EditorView` paints the strip above its bars and
  text, so every split shows its own document's path. Only an editor a window's tab
  presents shows it, and only when its document's scheme has a filesystem
  provider that can list it (`file:`, and `mem:` in tests): untitled
  documents, terminals, and composite views have none. Painting and clicks never call JavaScript. The
  `breadcrumbs.visible` setting (default on) and a Toggle Breadcrumbs command
  show or hide it everywhere.
- **Segments are model policy.** A plain function in `knot-model` turns a
  document URI and the workspace roots into segments, each with a label and the
  directory it lists. Inside a root, the first segment is the root's name;
  outside every root, segments run from `~` when the file is under the home
  directory and from `/` otherwise. The strip follows renames, moves, and root
  changes because it derives segments from the document while laying out.
  When the strip is too narrow, it drops leading segments and keeps the file
  segment visible.
- **Nested dropdowns.** Clicking a segment opens a list popup anchored below
  it. Folders come first, then files, each sorted by name, each with its icon
  from the icon registry; entries the ignore policy hides are left out, and
  ignored entries are dimmed. The file segment's list selects the current
  file. Right, or clicking a folder, opens that folder's list beside the row;
  Left closes the innermost list. Typing narrows the innermost list through
  the shared `knot_model::matching` matcher, Backspace edits the query, and
  Escape clears the query, then closes the innermost list. Clicking outside
  dismisses all levels. Breadcrumbs paint no resource decorations.
- **The popup is a reusable native component.** An anchored stack of list
  levels, owned by the window, in the `Popup` focus layer like context menus,
  so the key router still matches first and the popup's own keys run after it.
  Its state (levels, selection, query, filter results, generation) is model
  data with plain tests; the app renders it and feeds it listings. D236 symbol
  segments can reuse it.
- **Listings are native I/O.** Each level lists its directory through
  `knot_model::files::list` off the foreground, with the window's ignore
  policy. A result applies only while its level and generation still exist; a
  failed listing shows a message row.
- **Opening uses the open path.** Enter or a click on a file opens it through
  `product::operations::open_document` in the editor's pane, as a preview when
  preview tabs are on, exactly as a single click in the explorer does.
  Shift+Enter opens it in a split to the right. Opening closes the popup.
- **Keyboard entry.** `workbench.jump-to-breadcrumbs` ("Jump to Breadcrumbs",
  with "navigation bar" among its search keywords), bound to `alt-home` in the
  Knot preset, targets the focused editor, opens the file segment's dropdown,
  and selects the current file. Left on the outermost list, or Right on a file
  row, moves the open dropdown to the previous or next segment. Escape on the
  outermost level, or opening a file, returns focus to the text. When the strip
  is hidden, the command still opens the dropdown, anchored at the top of the
  editor.

## Exclusions

- Symbol segments after the file: they need D236's symbol queries.
- Breadcrumbs for terminals (working directory) or non-file schemes.
- File actions in the dropdown (rename, delete, new file, reveal): the explorer
  owns them.
- A per-window navigation bar.

## Deferred

- Whether symbol segments share the strip or get their own strip (D236).
- How a too-narrow strip shows dropped segments, if dropping them proves
  confusing in review.

## Checkpoints

### 1. Breadcrumb strip

Deliverables:
- ✅ The segment function in `knot-model` with tests: inside a root, nested
  roots (the innermost wins), outside roots under home and not, a file at a
  root's top level.
- ✅ The strip painted at the top of `EditorView`, with color keys for its text,
  separators, and hovered segment, and their defaults in the built-in themes.
  Hovering highlights a segment; clicks do nothing yet.
- ✅ `breadcrumbs.visible` and Toggle Breadcrumbs, mirroring the status bar's
  setting and command.
- ✅ Docs: a Breadcrumbs section in
  `docs/architecture/editor-and-languages.md`, the setting in the settings
  reference that `docs/README.md` names.

Validation: model tests for segments; an app test that an editor of a file
lays out the strip, an untitled one doesn't, and toggling the setting hides
it; `just check`.

Review gate: the look of the strip in the real app (`Try:` commands open files
inside and outside roots and toggle the setting), the colors, and narrow
editors.

**Implementation context:**
- Segments: next to `ResourceUri::relative_path` in
  `crates/knot-model/src/resource.rs`, or a new
  `crates/knot-model/src/breadcrumbs.rs` exported from `lib.rs`.
- Painting: `src/app/editor/paint.rs` (`Render for EditorView`, where
  `render_bars` builds the strips above the text) and `src/app/editor/layout.rs`
  for the height the text loses.
- Workspace roots: the window's roots as `src/app/workbench.rs` and the
  [workspace roots](../architecture/workbench-and-lifecycle.md#workspace-roots)
  section expose them.
- Setting and command: `STATUS_BAR_VISIBLE` in
  `crates/knot-model/src/settings.rs`, `toggle_status_bar` in
  `src/app/product/commands.rs`, and `src/app/product/tests/status_bar.rs` for
  the test shape.
- Colors: `crates/knot-model/src/theme.rs` color keys and the bundled themes
  in `extensions/@knot/themes`.

### 2. Single-level dropdown

Deliverables:
- The popup model in `knot-model` with one level: the rows in entry order,
  selection, query and filtered rows, and listing generations. Tests for each
  transition and for stale listings.
- The native popup in `src/app`: one level anchored below a segment, rows with
  icons and dimmed ignored entries, pointer hover and clicks, keys in the
  `Popup` focus layer, Escape clearing the query and then closing, dismissal
  on an outside click or blur, and refocusing the editor.
- Listing through `files::list` off the foreground, applying a result only
  while its popup and generation are live, with an error row on failure.
- Opening a file through `open_document` in the editor's pane (preview as the
  explorer does), Shift+Enter to the right. Folder rows do nothing yet.
- Docs: the dropdown in the Breadcrumbs section, the popup in
  `docs/architecture/commands.md` next to context menus, and a decision entry
  in `docs/decisions/semantic-ui.md` (native anchored popup over the centered
  picker; nested lists over a tree) with its index line.

Validation: model tests; app tests that clicking a segment lists a memory
filesystem directory with folders first, the file segment selects the current
file, typing filters, Enter opens the file as a preview in the same pane,
Shift+Enter splits, Escape clears and then closes, and a listing that arrives
after the popup closed changes nothing; `just check`.

Review gate: the look and feel of one dropdown in a real project: anchoring,
rows, filtering, and opening files.

**Implementation context:**
- Popup focus layer and dismissal: `Focus::Popup` in `src/app/product.rs`
  and the helper in `src/app/context_menu.rs`, whose dismissal and refocus
  flow the new popup follows (it is not a gpui-component menu, since it needs
  filtering, nesting, and async rows).
- Anchored native surfaces to mirror: `src/app/completion.rs`
  (`render_completion` positioned from an anchor) and
  `src/app/editor/popovers.rs`.
- Listing: `knot_model::files::list` in `crates/knot-model/src/files.rs`,
  `files_ignore_policy` in `src/app/settings.rs`.
- Icons: `src/app/icons.rs` and the icon registry used by tree rows in
  `src/app/tree_view.rs`.
- Matching: `crates/knot-model/src/matching.rs`.
- Opening: `open_document` in `src/app/product/operations.rs` with a
  `DocumentDestination` for the editor's pane.

### 3. Nested levels

Deliverables:
- The popup model becomes a stack of levels: Right or a click on a folder row
  opens its level, Left closes the innermost, the query and filter belong to
  the innermost level, Escape unwinds one level at a time, and each level's
  listing carries its own generation. Tests for each transition and for a
  listing that arrives for a closed level.
- The native popup anchors a child level beside its row, keeps the parent
  rows visible with the opened folder marked, and dismisses all levels on an
  outside click.
- Docs: nesting in the Breadcrumbs section.

Validation: model tests; app tests that Right and a click open a nested level
listing that folder, Left and Escape unwind, typing filters only the innermost
level, opening a file from a nested level opens it and closes every level, and
a late listing for a closed level changes nothing; `just check`.

Review gate: browsing deep folders with the mouse and keys.

**Implementation context:**
- The single-level model and popup from checkpoint 2.
- Positioning beside a row: the anchoring code from checkpoint 2, kept inside
  the window bounds the way `src/app/completion.rs` places its list.

### 4. Keyboard entry

Deliverables:
- `workbench.jump-to-breadcrumbs` with its keywords, bound to `alt-home` in
  the Knot preset, opening the file segment's dropdown on the focused editor's
  captured target, including when the strip is hidden.
- Left and Right moving the open dropdown between segments, and Escape or
  opening returning focus to the text.
- Docs: the command and binding in the Breadcrumbs section and the keybinding
  reference that `docs/README.md` names.

Validation: app tests that the command opens the file's siblings with the file
selected, Left and Right move between segments at the outermost level, Escape
refocuses the editor, the command with no editor does nothing, and the binding
resolves in the Knot preset; `just check`.

Review gate: the full keyboard workflow in the real app.

**Implementation context:**
- Command: `#[command(...)]` declarations in `src/app/product/commands.rs`,
  with keywords as the command keyword feature defines them.
- Binding: the Knot preset table in `src/app/commands/keymaps/presets.rs`
  (`alt-home` is unbound there).
- Captured targets: [commands](../architecture/commands.md#dispatch).

## Finishing

Remove this plan and the roadmap item once all checkpoints land; the design
lives in the docs updated above.
