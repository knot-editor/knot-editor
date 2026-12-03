# D261 — Focus an editor from an extension

Source: [roadmap D261](../roadmap.md#editing-and-languages).

## Outcome

Double-click or Enter on an outline row puts the caret at the symbol and moves
the focus to the editor the outline follows. Today the outline calls
`windows.focus(window)`, which focuses the active tab of the focused pane: the
outline itself.

## Design

- `EditorHandle.focus(): Promise<void>` in `knot.d.ts`, next to
  `focusBarField`. It makes the editor's tab its pane's active tab, focuses that
  pane, and, for an editor inside a composite (a diff side), makes it the
  composite's focused member. It rejects with InvalidTarget once the editor is
  gone, as the other handle operations do.
- The outline's `goToSymbol` calls `editor.focus()` on the handle it already
  holds instead of `windows.focus(window)`.

Excluded: a generic `workbench.focus(target)` for trees and terminals; nothing
needs it yet.

## Checkpoint 1 — Editor focus API and the outline ✅ (review gate pending)

Deliverables: the `editorFocus` host operation and `EditorHandle.focus()`; the
outline focuses the editor on double-click and Enter.

Implementation context:

- Host operation in `src/app/extensions/host/handlers.rs`, mirroring
  `editorFocusBarField` (`FocusBarFieldArguments` decodes an
  `EditorAuthority` at index 2; `host.contextual_editor` in
  `src/app/extensions/host.rs` resolves it). The foreground part locates the
  editor's tab in its window and focuses it through a product window method
  beside `activate_tab` / `focus_pane_surface` in `src/app/product.rs`; for a
  composite member, set the composite's focused leaf first (see
  `focused_leaf` in the workbench view tree and `focus_composite_editor` in
  `src/app/product/driver/window.rs`).
- JS: `focusBarField` in `crates/knot-host/src/js/bootstrap.ts` shows how an
  editor handle sends its authority; declare `focus()` on `EditorHandle` in
  `crates/knot-host/src/js/knot.d.ts`. Add it to the fake host in
  `scripts/extensions/testing/host.ts` (beside `focusBarField`, including the
  `guard` wrapper) and record calls so package tests can assert them.
- Outline: `goToSymbol` in `extensions/@knot/outline/src/extension.ts`.

Validation:

- Rust host test that `focus()` focuses a document editor and a diff side, and
  rejects for a closed editor (near the existing editor handle operation tests
  in `src/app/product/tests`).
- `crates/knot-ext-workbench/tests/workbench/outline.rs`: double-click and Enter
  leave `window.editor_focused` true and the outline unfocused.
- `extensions/@knot/outline/test/outline.test.ts`: Enter and double-click call
  `focus`, click does not.
- Contract coverage in `scripts/extensions/contract.test.ts` and
  `scripts/extensions/examples/coverage.js` if they list every handle method.
- `just check`.

Review gate: open a Rust file, show the outline (Cmd+3), click a symbol (the
caret moves, typing searches the outline), then double-click or press Enter on
one (focus is in the editor). Repeat inside a diff opened from the changes
tree.
