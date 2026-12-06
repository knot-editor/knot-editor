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

## Checkpoint 1a: Native conditions, admission, and the palette 🚧

- Deliverable: native `#[command]` declarations take `when`; window and
  application key contexts exist natively; admission refuses commands whose
  condition is false; the palette and native fallback palette leave them out.
  Remove Folder from Workspace… and Make Primary Folder… need the window key
  `workspace.multiRoot`.
- Implementation context:
  - `crates/knot-model/src/commands/catalog.rs`: add `when` to
    `CommandDefinition` and `CommandMetadata`, a parsed `Condition` type with
    its validation, and `Condition::holds(&ContextScope)`, a new plain struct
    of view kind, view contexts, window keys, and application keys.
  - Window and application key storage: mirror the lifecycle-keyed
    `key_contexts` of `crates/knot-model/src/editor.rs` (`set_key_context`,
    owner removal) in a model type held by the window (`src/app/product`) and
    an application global, with a native owner for keys Knot sets.
  - Scope building: extract from `key_scope` in
    `src/app/product/key_routing.rs` a function from a captured target to a
    `ContextScope`.
  - Admission: the dispatch entry in `src/app/commands/dispatch.rs` and child
    admission (`admit_child`, `admit_lifecycle` in
    `src/app/commands/extension.rs`).
  - `#[command]` attribute in `crates/knot-handler-macros/src/lib.rs`
    (validated in its tests).
  - Palette: `list_commands` in `src/app/extensions/host/handlers.rs` and the
    native fallback palette.
  - `workspace.remove-folder` and `workspace.make-primary-folder` in
    `src/app/product/commands.rs`; set `workspace.multiRoot` from root changes
    in `src/app/product/roots.rs`.
  - Docs: commands dispatch and key contexts; revise the "Keymaps" decision on
    `when` clauses.
- Validation: model unit tests for parsing and `holds` (each scope, negation,
  view terms, no condition); macro tests for `when`; product tests that the
  folder commands are unavailable and absent from `commands.list` with one
  root, and available with two.
- Review gate: open the palette with one root, add a second root, and open it
  again, checking Remove Folder from Workspace… and Make Primary Folder….

## Checkpoint 1b: Extension API

- Deliverable: extensions declare `when` and set window and application key
  contexts; teardown clears them.
- Implementation context: `when` in `CommandOptions` and
  `workbench.setKeyContext(name, active, window?)` in
  `crates/knot-host/src/js/knot.d.ts`; the protocol types in `knot-protocol`;
  registration and a host operation in `src/app/extensions/host/handlers.rs`;
  clear the lifecycle's keys in teardown next to `remove_owner_state` in
  `src/app/editor.rs`. Docs: the extension API part of commands.
- Validation: product tests that an extension command with `when` is
  unavailable and absent from `commands.list` until the key is set, at
  application and window scope; teardown clears the keys; invalid `when` terms
  are rejected at registration.
- Review gate: write Try: commands to post-init.js that register a command with
  `when: ["try.on"]` and toggle `try.on` at application scope; open the palette
  before and after toggling, and invoke the command by name.

## Checkpoint 2a: Key fall-through

- Deliverable: a binding whose command's condition is false does not match;
  the next-ranked binding or native input gets the key.
- Implementation context: `crates/knot-model/src/commands/keymaps.rs`
  (`resolve`, `resolve_in`, `resolve_text`) and
  `crates/knot-model/src/commands/key_router.rs` take an availability filter so
  resolution walks ranked candidates past unavailable ones, pending sequences
  included; the window passes one built from the focused scope in
  `src/app/product/key_routing.rs`. Docs: commands keymaps.
- Validation: keymap model tests for fall-through to a lower binding, to native
  input, inside a sequence, and for text bindings; a product test that a key
  types text while its command's condition is false.
- Review gate: bind a key both globally and to the Try: command in
  post-init.js, toggle `try.on`, and press it.

## Checkpoint 2b: Disabled menu items

- Deliverable: context menus and the native menu bar show commands whose
  condition is false as disabled.
- Implementation context:
  - Context menus: `src/app/context_menu.rs`, `src/app/product/surface_menu.rs`,
    and `src/app/menus.rs` mark items disabled using the clicked surface's
    scope.
  - Menu bar: `set_menus` in `src/app/product/launch.rs` and the window's menu
    action handlers (including `ContributedMenuCommand`); register handlers
    only while the condition holds, so gpui's `is_action_available` greys the
    item on menu open.
  - Notify windows when any scope's keys change (all windows for application
    keys).
  - Docs: commands menus and context menus; revise the "Menu items" decision.
- Validation: product tests for a disabled context-menu item and for the menu
  action's availability with the condition false and true.
- Review gate: add the Try: command to a context menu and the menu bar in
  post-init.js, toggle `try.on`, and open both.

## Checkpoint 3: Disabled buttons

- Deliverable: tree actions and layout buttons paint disabled, and ignore
  clicks, while their command's condition is false for their target.
- Implementation context: action rendering in `src/app/tree_view.rs`; the
  toolbar and control buttons in `src/app/view_layout.rs` (shared by
  composites and popovers, `src/app/composite_view.rs`); scopes from each
  surface's own target via checkpoint 1a's builder. Docs: semantic UI.
- Validation: tests in `src/app/tree_view/tests.rs` and the view-layout tests
  that a conditioned action renders disabled, does not dispatch, and
  re-enables when the key is set.
- Review gate: add a Try: tree or composite button bound to the Try: command
  and toggle `try.on`.

## Checkpoint 4: Move existing commands onto conditions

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
- Validation: product tests for a sample of migrated native and extension
  commands in `commands.list` with an editor and a terminal focused.
- Review gate: open the palette from a terminal and from an editor and compare
  the lists.
