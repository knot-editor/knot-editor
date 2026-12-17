# D180 — Modal surface

Status: 🚧 proposed. Roadmap item [D180](../roadmap.md).

## Goal

Knot shows auxiliary content the way a normal desktop app does. A modal is
a native sheet on macOS and a dialog the OS ties to its parent window on
Windows and Linux; About is an ordinary floating window. Both hold a toolbar
over a layout, the same content as a composite tab, a popover, or a layout
tool window. Packages open modals through `workbench.openModal`, and native
code builds the same layout data. Every control in a layout (checkbox,
button, dropdown) takes keyboard focus, so a modal can be a real form. Later
modal consumers are the trust prompt (D124 checkpoint 5), the push dialog
(D293), and dialogs such as a diff or a commit dialog.

## Design

- **Content is a layout.** `title`, `toolbar`, and `layout` as for a
  composite ([view layout](../../src/app/view_layout.rs)). As for a popover,
  the layout may hold no view: only labels and controls is valid. There is no
  separate dialog layout or button set. A dialog's buttons are a `controls`
  row, and its fields are `editor` members with `frame: true`.
- **A modal is a native dialog window.** gpui's `WindowKind::Dialog`: a sheet
  on macOS, a window owned by its parent that disables it on Windows, and a
  transient modal dialog on X11 and Wayland. The OS blocks the parent and
  draws the chrome; Knot draws no scrim or panel. A sheet has no close
  button: Escape and the modal's own buttons close it. On Windows and Linux
  the dialog's close button closes it too.
- **The parent window owns the modal.** The modal belongs to its parent
  `KnotWindow`, which keeps its layout, focus, and key routing; the dialog
  window renders the layout and passes its keys to the parent. A window holds
  at most one modal: opening a second rejects `OperationInProgress`. There are
  no nested modals. gpui attaches a dialog to the main (active) window, so a
  modal opens only on the main window until gpui takes a parent; opening one
  on another window rejects.
- **Size.** Without `width` or `height`, the modal sizes to its content.
  With them it takes `{ pixels }` that zoom scales. It is capped to the
  parent window, and content that does not fit scrolls.
- **Focus and keys.** While a modal has focus, keys resolve against the
  focused member's view and contexts, plus a `modal:<id>` context. Workbench
  and global bindings are blocked, except commands with the `Application`
  participant (Quit) and the editing commands (Undo through Select All). Escape goes to the keymap first, so Vim in a modal
  editor keeps it. Escape left unclaimed closes a dismissable modal.
- **Focusable controls in every layout.** Each checkbox, button, and dropdown
  is a focus stop with a visible focus ring. Space toggles or presses, Enter
  presses, and Space, Enter, or Down opens a dropdown. Tab and Shift+Tab move
  through the stops in layout order and wrap. A stop is a control, a tree, or
  a framed editor; an unframed editor keeps Tab for editing. Framed editors
  hold a `field` key context, and the presets bind Tab and Shift+Tab there to
  `layout.focus-next` and `layout.focus-previous`. On a control these keys are
  native. On open, focus goes to the `focused` member, else to a control
  marked `focused`, else to the first stop.
- **Lifecycle.** A modal belongs to the lifecycle that opened it and closes
  when that lifecycle unloads. The handle has `update`, `close`, and
  `onDidClose`, whose reason is `"escape"`, `"window"` (the window closed), or
  `"command"` (`modal.close`). `modal.close` closes the modal of its target, so
  a Cancel button needs no package code. `dismissable: false` turns off
  Escape. Modals are never restored.
- **Floating window.** A native window with standard chrome that shows a
  layout and belongs to no workbench window. It is not recorded in the
  session and is not one of the editor windows commands target. Its close
  button and ⌘W / Ctrl+W close it, and Quit and the other `Application`
  commands and the editing commands run from it, so Copy copies About's
  selected text. It takes no other keys until a window needs them.
- **About.** A floating window as macOS shows it on every platform: the
  icon, the name, the version, and the commit, centered, with no title and no
  buttons. Its text is selectable.
- **Configuration error.** A failed launch opens one floating window, the
  only window, with the phase, the location, a read-only editor holding the
  cause and stack, and Copy and Quit buttons. Closing it quits.
  `personal_config_error.rs` and its dedicated window go away.

## Exclusions

- Nested modals, and modals that drag or resize.
- Pickers, inputs, the palette, and popup menus over a modal.
- Full key routing, focus, and Tab in a floating window: they come with the
  first floating window that has fields, such as a settings window.
- The entitlement consent window stays as it is.
- The trust prompt moves in D124 checkpoint 5, and the push dialog in D293.

## Deferred decisions

- Whether confirmations and messages (`showConfirm`, `showMessage`) move off
  the native prompt onto modals.

## Checkpoints

### 1. Focusable controls and Tab order in layouts ✅

Completed. Behavior is in
[commands](../architecture/commands.md#layout-fields-and-controls) and the
[UI API](../extension-api/ui.md); the stop order is
`crates/knot-model/src/focus_stops.rs`. A controls row is a view-tree member
(`controls`) that a keyboard-run command has as its focus. With nothing marked
`focused`, focus opens on the first view before the first control. Control
focus survives an update by the row's position. Tab in the Commit message
moves on rather than inserting a tab, by choice.

### 2. Floating window, and About in it 🚧

Deliverables:
- A floating window that shows a layout, with native chrome, sized to its
  content, following the theme and zoom, outside the session and the
  editor-window registry.
- Its close button and ⌘W / Ctrl+W close it; `Application` and editing
  commands run from it.
- `Knot: About` opens it as designed, or focuses the one already open.

Validation: product tests covering open, a second About focusing the first,
close by command and by the window, Quit from it, and no session record.

Review gate: run `Knot: About`, close it with ⌘W, open it again and close it
with its close button; `just check`.

Scope decision: checkpoint 2 first shipped About on an in-window modal (a
scrim and a panel in `KnotWindow`). About leaves that modal here; checkpoint
3 moves the modal into a dialog window. A floating window's width is given
(zoomed) and only its height follows the content, as for a modal. Its
`Application` commands other than closing, Minimize, and Zoom run in the
workbench window activated last.

Built for About first ✅: controls `icon` items with the native `knot`
icon, `selectable` labels, and `align: "center"` rows (see the
[UI API](../extension-api/ui.md)); in a modal, global bindings and the
menus also reach the editing commands
([commands](../architecture/commands.md)).

**Implementation context:** `src/app/product/about.rs`, `src/app/layout_view.rs`
(`Sizing::Natural`), window opening in `src/app/product/launch.rs`, and the
registry in `src/app/product.rs` (`windows`, `active_window`).

**Model:** Opus: a second kind of native window.

### 3. Modals in native dialog windows

Deliverables:
- The modal from the first checkpoint 2 renders in a `WindowKind::Dialog`
  window instead of the scrim and panel, sized to its content.
- The dialog window's keys route through the parent's modal routing; the
  dialog's close button on Windows and Linux closes the modal.
- Opening a modal on a window that is not the main window rejects.
- Closing the parent closes the modal.

Validation: product tests covering open, keys typed in the dialog reaching
the modal's views, Tab, Escape (dismissable or not, and claimed by Vim),
`modal.close`, blocking of workbench and global bindings, Quit, the
main-window check, and the parent closing.

Review gate: none of its own; checkpoint 4's Try: command shows the sheet.
`just check`.

**Implementation context:** `src/app/product/modal.rs` (the modal layer),
`src/app/product/key_routing.rs`, and gpui's `WindowKind::Dialog` in
`gpui_platform_macos` (`beginSheet` on `mainWindow`).

**Model:** Opus: keys cross windows.

### 4. `workbench.openModal`

Deliverables:
- `workbench.openModal(window, { title, toolbar, layout, width?, height?,
  dismissable? })` returns a handle with `update`, `close`, and
  `onDidClose(reason)`.
- The modal's views in the window snapshot packages observe, and editor
  view handles that resolve in a modal.
- Lifecycle teardown closes the modals a lifecycle owns, and keyed members
  survive `update`.
- Types in `knot.d.ts`, docs in `docs/extension-api/ui.md`, and coverage in
  `scripts/extensions/examples/coverage.js`.
- A Try: command in post-init.js that opens a form modal.

Validation: host engine tests (open, update, close reasons, unload,
`OperationInProgress` on a second modal, invalid target) and a product test
driving a form modal from a package.

Review gate: run the Try: command, check the sheet slides from the title bar,
then fill the form by keyboard and submit;
`just check`.

**Implementation context:** mirror the popover operations in
`src/app/extensions/host/composites.rs` and
`src/app/extensions/host/handlers.rs`, `crates/knot-host/src/js/bootstrap.ts`,
`crates/knot-protocol/src/lib.rs`, and the close-event pattern of
`onDidClosePopover`.

**Model:** Sonnet.

### 5. Configuration error in a floating window

Deliverables:
- The failed launch opens only the error's floating window, with the
  read-only editor and Copy and Quit buttons; no workbench window opens.
- Closing it quits.
- `src/app/personal_config_error.rs` is removed.

Validation: product tests covering the only window open with no session
record, the text and Copy on the clipboard, and Quit and close quitting.

Review gate: break `post-init.js`, launch, check the single window, then Copy
and Quit; `just check`.

**Implementation context:** the `Err(diagnostic)` branch in
`src/app/product/launch.rs`, which bypasses `open_launch_windows` and session
recording. Reuse `ConfigDiagnostic::clipboard_text`. The stack goes into a
read-only buffer for the editor member. The floating window gains buttons
here, and with them clicks and their commands.

**Model:** Sonnet.

### 6. A dialog's parent in gpui

Deliverables:
- A pull request to gpui adding a parent window to `WindowOptions` for
  `WindowKind::Dialog`: macOS takes the parent's sheet in place of
  `mainWindow`, Windows the parent in place of `GetActiveWindow`, and X11 and
  Wayland the given parent.
- Once released, Knot passes the modal's window and drops the main-window
  check.

Review gate: the pull request, before it is opened; then a modal opened by a
package on a background window attaches to that window.

**Model:** Opus.

## Docs to update on completion

`docs/decisions/semantic-ui.md` (modals as native dialogs, floating windows,
focusable controls), `docs/architecture/semantic-ui.md`,
`docs/architecture/commands.md` (modal and layout keys),
`docs/architecture/workbench-and-lifecycle.md` (floating windows,
configuration error at startup), and `docs/extension-api/ui.md`.
