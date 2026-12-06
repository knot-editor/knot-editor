# D250 — Command availability

Source: [D250](../roadmap.md). Touches [commands](../architecture/commands.md),
[semantic UI](../architecture/semantic-ui.md), and the
[command and menu decisions](../decisions/commands-and-settings.md), which this
plan revises.

## Outcome

A command can declare a condition. Where the condition is false for a target,
the palette leaves the command out, keys skip its binding, menus and command
buttons show it disabled, and invoking it is unavailable. Commands without a
condition behave as they do today. Remove Folder from Workspace… and Make
Primary Folder… need more than one root, and editor-only commands no longer
show in the palette while a terminal has focus.

## Design

- **One availability model.** A false condition *is* the unavailable outcome:
  admission checks it on every path (keys, palette, menus, buttons, scripted
  and nested `commands.invoke`) before routing to participants. Handlers keep
  checking what an await can change, and checks that depend on fast-changing
  state (such as the caret) stay as `commands.unavailable()`.
- **Conditions.** `when` is a list of terms that must all hold. A term is a
  key context name, `!name`, or a view-kind term `view:<kind>` / `!view:<kind>`.
  No `||`, comparisons, or values. Extensions pass `when` in `CommandOptions`;
  native `#[command]` declarations take a `when` attribute. A command without
  `when` costs nothing: listing, routing, and admission skip evaluation.
- **Key contexts in three scopes.** Today's editor key contexts
  (`Editor.setKeyContext`, plus native `completion`, `popover:<id>`,
  `lineAction`) stay the view scope. Two wider scopes are added, both
  lifecycle-owned like the view scope and cleared by teardown:
  window and application, set by
  `workbench.setKeyContext(name, active, window?)` (application scope
  without `window`). Native code sets keys the same way, such as the
  window's `workspace.multiRoot`. A term holds when the key is set in the
  application, the target's window, or the target's focused view (with the
  contexts open popovers and zones add, as key routing already does).
  `view:<kind>` holds for the focused view's kind and is native, never stored.
  Keymap bindings' `context` option looks names up in the same scopes.
- **Target scope.** One model function evaluates a condition against a scope:
  view kind, the view's live contexts, the window's keys, and the
  application's keys. The window builds it from a captured target, as
  `key_scope` does for keys; the palette builds it from its origin, a button
  from its own target (tree row's view, composite tab), a menu from its
  clicked surface.
- **Keys fall through.** A binding whose command's condition is false does not
  match: the next-ranked binding for the key, or native input, gets it, as in
  VS Code. This replaces "an unavailable command does not select another
  binding" for conditions; a command that throws unavailable still swallows the
  key.
- **Disabled, never hidden, in menus and buttons.** Context-menu items, the
  native menu bar, tree actions, and layout buttons (composite toolbars,
  popover controls) paint disabled when the command's condition is false for
  their target, so menus do not reshuffle. The menu bar uses gpui's validation
  on menu open (`is_action_available`): the window registers a menu item's
  action handler only while its condition holds. Changing a key context
  re-renders the affected windows (all of them for application keys).
- **Palette.** `commands.list(view)` and the native fallback palette omit
  commands whose condition is false for the origin.

Excluded: an expression language beyond conjunction and negation; keys with
values; enablement callbacks into JavaScript; inferring conditions from a
native command's participants. Git and VCS commands move onto conditions in
[version control fixes](vcs-fixes.md), checkpoint 3, not here.

Deferred: none.

Each checkpoint updates the docs its change touches:
[commands](../architecture/commands.md),
[semantic UI](../architecture/semantic-ui.md), and the "Keymaps" and "Menu
items" sections of [command decisions](../decisions/commands-and-settings.md),
which currently reject `when` clauses and disabled menu states.

## Checkpoint 1a: Native conditions, admission, and the palette ✅

Native `#[command]` declarations take `when`; window and application key
contexts exist natively (`workspace.multiRoot` is set from root changes);
admission refuses commands whose condition is false, and the palette and
`commands.list` omit them. See [commands](../architecture/commands.md).
`commands.list()` without a view evaluates against application keys only.

## Checkpoint 1b: Extension API ✅

Extensions pass `when` in `CommandOptions` (malformed terms are refused at
registration) and set window and application key contexts with
`workbench.setKeyContext(name, active, window?)`; teardown clears them. See
[commands](../architecture/commands.md).

## Checkpoint 2a: Key fall-through ✅

A binding whose command's condition is false does not match; the next-ranked
binding or native input gets the key, in sequences and text bindings too. See
[commands](../architecture/commands.md). Composition (preedit) stays suppressed
wherever a text binding exists, whether or not its command is available.

## Checkpoint 2b: Disabled menu items ✅

Context menus and the native menu bar show commands whose condition is false as
disabled; the bar refreshes when the active window renders or activates. gpui
validates menu actions by type, so an unavailable bar item carries an action
nothing handles. See [commands](../architecture/commands.md#menus).

## Checkpoint 3: Disabled buttons ✅

Tree actions (frame, row, and row menu), composite and popover toolbars, and
layout toolbars and controls paint disabled and ignore clicks while their
command's condition is false for their target. Composite and popover toolbars
refresh one frame after the change, since they cannot query while rendering.
See [semantic UI](../architecture/semantic-ui.md).

## Checkpoint 4: Move existing commands onto conditions 🚧

- Deliverable: native and extension commands outside Git and VCS declare
  conditions where their check depends only on the focused view or
  slow-changing state.
- Implementation context:
  - Native: audit the palette commands in `src/app/product/commands.rs` that
    need an editor or terminal and give them `when = "view:editor"` /
    `view:terminal`.
  - Extensions: audit every `commands.unavailable()` in `@knot/chrome`
    (`extension.ts`, `terminal.ts`), `@knot/diff` (`extension.ts`, which can
    set a diff key context on its editors), `@knot/explorer` (`actions.ts`,
    `clipboard.ts`, `commands.ts`), `@knot/find`, `@knot/search-everywhere`,
    and `@knot/search` (`resultsTab.ts`). Checks on `context.editor === null`
    become `view:editor`; per-row or caret checks stay.
- Scope decision: Save, Save As, and Find stay as they are: Save targets the
  tab, and Find also runs while its bar has focus (the `bar` view kind). Explorer,
  search, diff toggles, and chrome checks are per-row, per-tab, or arguments.
  Migrated: Set Language Mode, Show Completions, Jump to Breadcrumbs (editor);
  Rename Session, Open as Editor Tab, Return to Tool Window (terminal); Go to
  Line, Go to Symbol, Compare with Saved (editor); diff Next/Previous
  Difference (`diff` context).
- Validation: product tests for a sample of migrated native and extension
  commands in `commands.list` with an editor and a terminal focused.
- Review gate: open the palette from a terminal and from an editor and compare
  the lists.
