# D180 — Modal surface

Status: 🚧 proposed. Roadmap item [D180](../roadmap.md).

## Goal

A window can show a modal: a centered panel over a scrim that holds a
toolbar over a layout, the same content as a composite tab, a popover, or a
layout tool window. Packages open modals through `workbench.openModal`, and
native code builds the same layout data. Every control in a layout
(checkbox, button, dropdown) takes keyboard focus, so a modal can be a real
form. `Knot: About` and the personal configuration error move onto it. Later
consumers are the trust prompt (D124 checkpoint 5), the push dialog (D293),
and dialogs such as settings, a diff, or a commit dialog.

## Design

- **Content is a layout.** `title`, `toolbar`, and `layout` as for a
  composite ([view layout](../../src/app/view_layout.rs)). As for a popover,
  the layout may hold no view: only labels and controls is valid. There is no
  separate dialog layout or button set. A dialog's buttons are a `controls`
  row, and its fields are `editor` members with `frame: true`.
- **Size.** Without `width` or `height`, the modal sizes to its content as a
  popover does. With them it takes `{ pixels }` that zoom scales. It is capped
  to the window, and content that does not fit scrolls.
- **One modal per window, under the transient slot.** A window holds at most
  one modal. Pickers, inputs, the palette, and popup menus open above it, so a
  modal's command can ask through a picker. While a modal is open, the
  workbench behind it takes neither pointer nor keys. There are no nested
  modals: opening a second one rejects `OperationInProgress`.
- **Focus and keys.** The modal's views and controls join the view tree under
  the window. While focus is inside a modal, keys resolve against the focused
  member's view and contexts, plus a `modal:<id>` context. Workbench and
  global bindings are blocked, except commands with the `Application`
  participant (Quit). Escape goes to the keymap first, so Vim in a modal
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
- **Configuration error.** A failed launch opens one ordinary Knot window with
  an empty workbench. The window is not recorded in the session and restores
  nothing. It shows a non-dismissable modal with the phase, the location, a
  read-only editor holding the cause and stack, and Copy and Quit buttons.
  Closing the window quits. `personal_config_error.rs` and its dedicated
  window go away.

## Exclusions

- Nested modals, and modals that drag or resize.
- The entitlement consent window stays as it is.
- The trust prompt moves in D124 checkpoint 5, and the push dialog in D293.

## Deferred decisions

- Whether confirmations and messages (`showConfirm`, `showMessage`) move off
  the native prompt onto modals.

## Checkpoints

### 1. Focusable controls and Tab order in layouts 🚧

Scope decisions:
- A controls row is a layout member like a view: it is in the view tree as a
  `controls` node and holds focus for one of its items, so a command run from
  the keyboard has the row as its focus. A click runs a control without
  moving focus, as before.
- Without a `focused` member or control, focus opens on the first view and
  only then on the first stop, so composites whose first member is a header
  row keep focus on their editor.
- A control's focus survives an update by the row's position, since rows have
  no key.
- Enter does nothing on a checkbox. Popovers and zones hold no controls, so
  they are unchanged.
- The stop order is in `knot_model::focus_stops`; the layout spec types live
  in `src/app/view_layout.rs`.

Deliverables:
- Controls become focus stops in every layout (composites, layout tool
  windows, popovers, zones), with a focus ring and Space and Enter activation.
- Tab order runs across controls, trees, and framed editors.
- Framed editors get the `field` context, and the presets bind
  `layout.focus-next` and `layout.focus-previous`.
- The vcs Commit tool reaches its checkboxes and its Commit button by
  keyboard.

Validation: model tests for the order of focus stops over a layout spec.
Product tests (composite and layout tool) that cover Tab cycling, Space on a
checkbox running its command, Enter on a button, and focus surviving a layout
update by key and position.

Review gate: in the Commit tool, Tab from the message editor through the
checkboxes to Commit, then press Space; `just check`.

**Implementation context:** `src/app/view_controls.rs` (controls painting and
clicks), `src/app/view_layout.rs` (`Layout`, member views, focused member).
Knot-side focus lives in `src/app/product.rs` (`Focus`) and keys in
`src/app/product/key_routing.rs`. Mirror the editor bars' native Tab between
fields (`docs/architecture/commands.md#editor-bars`). Put the stop order as
plain data in `knot-model`, next to the layout spec types it reads. Add
optional `focused` to control items in `crates/knot-host/src/js/knot.d.ts`
and to the transport in `knot-protocol`.

**Model:** Opus: focus ownership and key routing across views and non-view
stops.

### 2. Native modal surface, and About on it

Deliverables:
- A modal layer in `KnotWindow` that renders and owns a `Layout`: scrim,
  centered panel with its title, sizing, scrolling, and blocking of the
  workbench.
- Focus and key routing as designed: the `modal:<id>` context, the
  Application-only global commands, and Escape after the keymap.
- Pickers, inputs, and the palette open above the modal.
- The `modal.close` command, and the modal's views in the view tree.
- `Knot: About` shows the name, the version, and the commit as labels, with
  Copy and Close buttons.

Validation: product tests covering opening, focusing the first stop,
blocking of workbench and global bindings, Quit still running, an Escape that
Vim claims versus one left unclaimed, a picker over the modal that returns
focus to it, `modal.close`, and the window closing with a modal open. The
About test is updated.

Review gate: run `Knot: About`, Tab between Copy and Close, then Copy and
Escape; `just check`.

**Implementation context:** `src/app/transient.rs` and `src/app/product.rs`
(the transient slot, `Focus::Transient`), `src/app/product/render.rs` for the
overlay. Mirror `src/app/editor/popovers.rs` for a layout without a view and
for sizing to content, and `src/app/view_tree.rs` for membership.
`src/app/product/about.rs` replaces its picker. Bindings go in the keymaps
under `crates/knot-model/src/commands/`.

**Model:** Opus: a new window layer that changes focus and the key routing
invariants.

### 3. `workbench.openModal`

Deliverables:
- `workbench.openModal(window, { title, toolbar, layout, width?, height?,
  dismissable? })` returns a handle with `update`, `close`, and
  `onDidClose(reason)`.
- Lifecycle teardown closes the modals a lifecycle owns, and keyed members
  survive `update`.
- Types in `knot.d.ts`, docs in `docs/extension-api/ui.md`, and coverage in
  `scripts/extensions/examples/coverage.js`.
- A Try: command in post-init.js that opens a form modal.

Validation: host engine tests (open, update, close reasons, unload,
`OperationInProgress` on a second modal, invalid target) and a product test
driving a form modal from a package.

Review gate: run the Try: command, then fill the form by keyboard and submit;
`just check`.

**Implementation context:** mirror the popover operations in
`src/app/extensions/host/composites.rs` and
`src/app/extensions/host/handlers.rs`, `crates/knot-host/src/js/bootstrap.ts`,
`crates/knot-protocol/src/lib.rs`, and the close-event pattern of
`onDidClosePopover`.

**Model:** Sonnet.

### 4. Configuration error on the modal

Deliverables:
- The failed launch opens an unrecorded empty Knot window with the
  non-dismissable error modal.
- Closing that window quits.
- `src/app/personal_config_error.rs` is removed.

Validation: product tests covering one window open with no session record,
the modal's text and Copy on the clipboard, Escape doing nothing, and Quit
and window close quitting.

Review gate: break `post-init.js`, launch, check the single window, then Copy
and Quit; `just check`.

**Implementation context:** the `Err(diagnostic)` branch in
`src/app/product/launch.rs`, which bypasses `open_launch_windows` and session
recording. Reuse `ConfigDiagnostic::clipboard_text`. The stack goes into a
read-only buffer for the editor member.

**Model:** Sonnet.

## Docs to update on completion

`docs/decisions/semantic-ui.md` (a modal surface over layouts, focusable
controls), `docs/architecture/semantic-ui.md`, `docs/architecture/commands.md`
(modal and layout keys), `docs/architecture/workbench-and-lifecycle.md`
(configuration error at startup), and `docs/extension-api/ui.md`.
