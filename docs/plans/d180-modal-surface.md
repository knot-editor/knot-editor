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

### 2. Floating window, and About in it ✅

Completed. Behavior is in
[workbench and lifecycle](../architecture/workbench-and-lifecycle.md#windows)
and [commands](../architecture/commands.md#floating-windows); the window is
`src/app/product/floating.rs`, and About is also the Knot menu's first item.
Its width is given (zoomed) and only its height follows the content. Its
`Application` commands other than closing, Minimize, and Zoom run in the
workbench window activated last. Editing commands reach only a row of
controls; an editor member gets them in checkpoint 5. Until checkpoint 4 no
native surface opens a modal, so `modal.rs` expects dead code outside tests.

### 3. Modals in native dialog windows ✅

Completed. Behavior is in [commands](../architecture/commands.md#modals); the
dialog is `ModalWindow` in `src/app/product/modal.rs`. A picker or input
requested over a modal rejects `OperationInProgress` and the palette does
not open; a controls dropdown opens in the dialog. Without `width` the
dialog keeps the panel width, and only its height follows the content.
Closing a sheet makes the parent key again. The sheet opens in the middle
of the window until checkpoint 6's gpui fix; the real sheet was checked by
hand with a temporary command, otherwise only in product tests.

### 4. `workbench.openModal` ✅

Completed. Behavior is in [commands](../architecture/commands.md#modals) and
the [UI API](../extension-api/ui.md#show-a-modal); the host side is
`src/app/extensions/host/modals.rs`. An optional `id` names the modal's
`modal:<id>` context. A command that closes the modal it ran in finishes with
`InvalidTarget`, as for composites. Imperative control updates are D297.

### 5. Configuration error in a floating window ✅

Completed. Behavior is in
[workbench and lifecycle](../architecture/workbench-and-lifecycle.md#startup)
and [commands](../architecture/commands.md#floating-windows); the window is
`src/app/product/config_error.rs`. A floating window's controls run their
commands in the window itself, and an editor member takes the editing
commands. The buttons sit left-aligned: a controls row has no right align.

### 6. A dialog's parent in gpui

Deliverables:
- A pull request to `zed-industries/gpui` adding
  `WindowOptions::parent: Option<AnyWindowHandle>`, `None` by default so
  nothing changes for existing callers. A `Dialog` uses it in place of the
  platform's guess: macOS sheets on the parent (or on its attached sheet) in
  place of `mainWindow`, Windows takes it in place of `GetActiveWindow`, and
  X11 and Wayland in place of the keyboard-focused window. On X11 and Wayland
  a `Floating` window takes it too; other kinds ignore it.
- In the same pull request, a macOS sheet stays attached: opening it skips
  `setFrameTopLeftPoint`, which now moves it to the given bounds (the middle
  of the window), and `resize` keeps its top edge, where `setContentSize`
  keeps its bottom one. The window delegate's
  `window:willPositionSheet:usingRect:`, which gpui does not implement yet,
  drops it from under Knot's toolbar row. Knot gives that row's height
  with a new `Window::set_sheet_offset(Pixels)`, macOS only, modeled on
  `Window::set_traffic_light_position`; Knot calls it again when zoom
  changes the row. There is no `TitlebarOptions` field, which would break
  callers that list every field.

Checked against gpui 0.3.0 and gpui main on 2026-12-18: no parent option
exists and no pull request proposes one. `WindowKind::Dialog` is left
unchanged so nothing breaks; `AnchoredPopup` keeps its own parent in
`PopupOptions`, which also places it, while this field only names the
owner.
- Once released, Knot passes the modal's window and drops the main-window
  check (`cx.active_window()` now returns the key window on macOS, no longer
  the main window a sheet attaches to).

Review gate: the pull request, before it is opened; then a modal opened by a
package on a background window attaches to that window.

**Model:** Opus.

## Docs to update on completion

`docs/decisions/semantic-ui.md` (modals as native dialogs, floating windows,
focusable controls), `docs/architecture/semantic-ui.md`,
`docs/architecture/commands.md` (modal and layout keys),
`docs/architecture/workbench-and-lifecycle.md` (floating windows,
configuration error at startup), and `docs/extension-api/ui.md`.
