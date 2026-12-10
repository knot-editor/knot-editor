# Context menu polish

Status: 🚧 in progress. Source: context menus show no icons or key bindings,
tree row menus are not grouped, and the bundled menus' contents were never
reviewed. See [context menus](../architecture/commands.md#context-menus),
[trees](../architecture/semantic-ui.md), and the excluded menu features in
[commands and settings](../decisions/commands-and-settings.md).

## Outcome

- Every context menu item shows its command's icon at the left and its key
  binding at the right, drawn as the same key caps the welcome surface uses.
- Tree row menus are grouped with separators, like tab and content menus.
- The bundled menus (editor, terminal, tab, explorer, changes, tool windows,
  stripe buttons, notifications) offer the commands a user expects, in
  sensible groups, each with an icon.

## Design

- **Icons belong to commands.** A command declares an optional `icon` (an icon
  name, native or defined with `icons.define`): native commands through the
  `command` declaration macro (`icon = "..."`), packages through
  `commands.register({ icon })`. A menu item is only a command (with
  arguments, group, order, and scope): it takes the command's title, icon,
  and availability, and has no `title` or icon override. A tree action keeps
  its `label`, which is also its row button's tooltip. A tree action keeps its own `icon` (it
  is also a row button), and its menu entry falls back to the command's icon.
- **Key bindings** come from `CommandKeymaps::shown_bindings` for the clicked
  surface's view kind, the source the palette and welcome already use; an
  item shows its command's binding whatever its arguments. The key cap element moves out of `src/app/tree_view.rs`
  into a shared module, so trees and menus paint the same caps.
- **One menu builder.** Tab, content, and tree menus build their items through
  one function in `src/app/context_menu.rs` that takes entries (label, icon,
  keys, disabled, a click handler) and groups, so all three look alike.
- **Tree menu groups.** `TreeAction` gains `group` and `order`, sorted like
  `menus.add` items (groups alphabetically, ungrouped last, then order, then
  label), with a separator between groups. Row buttons ignore them.

Excluded: submenus, checkmarks, and tooltips (gpui-component menu items have
none).

## Checkpoints

### 1. Command icons 🚧

Commands carry an optional icon end to end; nothing paints it yet.

- `CommandDefinition` and `CommandMetadata` gain `icon: Option<String>`;
  the declaration macro accepts `icon = "..."`; the protocol's command
  registration and `commands.register` options accept `icon`; `knot.d.ts`
  documents it.
- Drop `title` from `MenuItem` and `MenuItemOptions`. Rename the two commands
  that relied on it so one title fits palette and menu:
  `workbench.close-pane` to "Close All Tabs" and
  `explorer.reveal-active-file` to "Reveal in Explorer".
- Update the commands-and-settings decision: icons are no longer excluded,
  and menu items carry no label.
- Tests: macro expansion, protocol round trip, catalog registration, a package
  test registering a command with an icon; menu tests no longer use titles.

**Implementation context:** `crates/knot-model/src/commands/catalog.rs`
(definition, metadata), `crates/knot-handler-macros/src/lib.rs` (mirror
`keywords`), `src/app/commands/declarations.rs`,
`src/app/commands/dispatch.rs` (metadata conversion around `keywords`),
`crates/knot-protocol/src/lib.rs` (command registration struct near
`keywords`), `crates/knot-host/src/js/knot.d.ts` (`commands.register`
options).

**Review gate:** `just check`.

**Model:** Sonnet.

### 2. Icons and key caps in tab and content menus

- Extract `keycap` and its row from `src/app/tree_view.rs` into a shared
  module (e.g. `src/app/keycaps.rs`).
- `src/app/context_menu.rs` gains the shared builder; each entry renders as a
  `PopupMenuItem::element` row with the icon (`AppIcon`, resolved through the
  icon registry), the label, and the key caps right-aligned; a disabled entry
  is muted.
- `MenuEntry` gains the command's icon; `open_surface_menu` resolves icons
  and `shown_bindings` for the target's view kind.
- Give a few bundled commands icons so the menus show them (cut, copy, paste,
  close, split).
- Tests: model test that `groups` carries the command icon; app test that the
  tab menu renders an icon and a key cap for a bound command.

**Implementation context:** `src/app/product/surface_menu.rs`
(`open_surface_menu`, `menu_groups`, `command_titles`),
`crates/knot-model/src/menus.rs` (`MenuEntry`, `entries`),
`src/app/tree_view.rs` (`keycap`, `style::keycaps`),
`src/app/extensions/host/handlers.rs` (existing `shown_bindings` use),
`src/app/product/tests/` for app tests.

**Review gate:** `just check`, then in the app right-click a tab, an editor,
and a terminal.

**Model:** Sonnet.

### 3. Grouped tree menus

- `TreeAction` gains `group` and `order` (protocol, `knot.d.ts`, the
  `@knot/vcs` contract that forwards actions).
- `TreeView::open_context_menu` sorts and groups actions and builds through
  the shared builder, keeping the running spinner entry; each entry shows the
  action's icon, else its command's, and the command's key caps for the
  tree's view kind.
- Tests: model or tree test for action ordering and separators; extend
  `src/app/product/tests/tree_context_menu.rs` for icons, key caps, and groups.

**Implementation context:** `src/app/tree_view.rs` (`open_context_menu`,
`actions_for_row`), `crates/knot-protocol/src/lib.rs` (tree action),
`extensions/@knot/vcs/src/contract.ts` and `rows.ts`,
`src/app/product/tests/tree_context_menu.rs`.

**Review gate:** `just check`, then right-click rows in the explorer and the
changes view.

**Model:** Sonnet.

### 4. Review command icons

List every native and bundled command with a proposed icon (or none), agree
on the list with the user, then apply it: `icon` on native declarations and
`commands.register` calls, each name native or defined with `icons.define`.
Commands of one family share a visual language (close, split, copy, Git
operations). The welcome surface's own icon map gives way to command icons
where they match.

**Implementation context:** native declarations (grep the `command(` macro
under `src/app`), `commands.register` calls under `extensions/@knot/*/src`,
`extensions/@knot/welcome/src/extension.ts` (`ICONS`),
`crates/knot-model/src/icons.rs` (`NATIVE_ICONS`).

**Review gate:** `just check`, then open the menus from checkpoints 2 and 3
and check no icon paints a question mark.

**Model:** Sonnet.

Checkpoints 5 to 7 each review one family of menus: first list, with the user,
each menu's current items and the proposed contents and groups, then apply the
agreed changes. An added command that lacks an icon gets one, following
checkpoint 4's list.

### 5. Review the editor, terminal, and tab menus

The `content` menus of editors and terminals, and the `tab` menu.

**Implementation context:** `extensions/@knot/chrome/src/menus.ts`,
`extensions/@knot/explorer/src/menus.ts`, and the `menus.add` calls of
language packages if any are added.

**Review gate:** `just check`, then right-click a tab, an editor (with and
without a selection), and a terminal.

**Model:** Sonnet.

### 6. Review the tree row menus

The explorer, changes, and notifications row menus: their actions' groups and
order, and which actions are `menuOnly`.

**Implementation context:** `extensions/@knot/explorer/src/rows.ts`,
`extensions/@knot/vcs/src/rows.ts`, `extensions/@knot/git/src/status.ts`,
`extensions/@knot/notifications/src/rows.ts`.

**Review gate:** `just check`, then right-click a file and a folder in the
explorer, a file and a group in the changes view, and a notification.

**Model:** Sonnet.

### 7. Review the tool window menus

The stripe button menu and any other menu of tool windows, moved onto the
shared builder if they do not use it yet.

**Implementation context:** `src/app/product/stripes.rs`,
`src/app/product/tools.rs`, `src/app/context_menu.rs`.

**Review gate:** `just check`, then right-click a stripe button and each tool
window's header.

**Model:** Sonnet.
