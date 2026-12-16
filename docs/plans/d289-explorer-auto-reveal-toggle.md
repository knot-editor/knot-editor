# D289 — Explorer auto-reveal toggle

Status: 🚧 approved, not started. Source: [roadmap D289](../roadmap.md).

## Outcome

- The explorer header's options menu (⋮) starts with an "Auto-Reveal Active
  File" entry that shows a checkmark while `explorer.autoReveal` is on, and
  clicking it flips the setting. Compact Folders moves into the same menu, also
  as a checked entry.
- While auto-reveal is off, the toolbar shows a "Reveal in Explorer" button that
  selects the active file once. While auto-reveal is on, the button is hidden.
- Every contributed tree can put frame actions in the same menu.

## Design

Follows IntelliJ's Project view: "Select Opened File" appears only when "Always
Select Opened File" is off, and the toggle sits in the view's options menu.

- **Frame actions in the options menu (native, all trees).** Frame actions
  marked `menuOnly` leave the toolbar and lead the tool window header's
  existing options menu (⋮), grouped and ordered as row context menus are,
  before Move to… and Remove from Sidebar. Entries share the row menu's
  disabled-condition and command-event paths, with no row
  (`invoke_action(None, …)`). The ⋮ menu has no keyboard path; the commands
  stay reachable from the palette.
- **Checked menu rows.** `MenuRow` gains `checked`. A checked row draws a
  checkmark in a leading gutter, which the menu reserves when any row can be
  checked. In a tree menu, a `toggled` action is checked: this applies to frame
  menus and row context menus alike. The doc on `TreeAction.toggled` says so.
- **Explorer.**
  - A new `explorer.toggle-auto-reveal` command flips `explorer.autoReveal`.
  - `toolbar()` adds it as a `menuOnly`, `toggled` frame action.
  - It also adds the existing Reveal in Explorer command (`file.reveal` icon) as
    a toolbar button only while the setting is off.
  - `settings.observe(AUTO_REVEAL)` re-sends the toolbar, as Compact Folders
    does.
- **Unchanged:** the `explorer.autoReveal` setting (default true) and the reveal
  command.
- Compact Folders becomes a `menuOnly`, `toggled` frame action, so the toolbar
  keeps New File, New Folder, and the conditional Reveal button.

Excluded: a context menu on the pane header or empty tree area; moving other
trees' actions into the menu.

## Checkpoints

### 1. Checked menu rows ✅

`MenuRow` has `checks` (gutter) and `checked`; tree row menus check `toggled`
actions, using the native `menu.check` icon. Tests: `popup_menu/tests.rs`,
`product/tests/tree_context_menu.rs`.

### 2. Frame actions in the options menu ✅

`menuOnly` frame actions lead the header's existing ⋮ menu instead of a new
"⋯" button, checked when `toggled`, with no keyboard path to the menu. See
[semantic UI](../architecture/semantic-ui.md) and `TreeAction` in `knot.d.ts`.
Tests: `product/tests/dock_header.rs`.

### 3. Explorer toggle 🚧

- The `explorer.toggle-auto-reveal` command.
- `toolbar()` adds the menu entry and the conditional Reveal in Explorer
  button, and moves Compact Folders into the menu.
- An `AUTO_REVEAL` observer calls `syncToolbar`.
- Tests:
  - The toolbar contents with the setting on and off.
  - The command flips the setting.
  - With the setting off, the button reveals the active file.
- Review: in the app, toggle the menu entry, check the checkmark and the
  button, and check that both icons render (no question mark).

**Implementation context:**
- `extensions/@knot/explorer/src/tree.ts` (`toolbar`, `syncToolbar`,
  `TOGGLE_COMPACT` as the pattern).
- `src/commands.ts` (the existing Reveal in Explorer command, line ~139).
- `src/extension.ts` (the `settings.observe(COMPACT_FOLDERS, …)` pattern).
- Tests go in `extensions/@knot/explorer/test/explorer.test.ts` and
  `crates/knot-ext-workbench/tests/workbench/explorer.rs`.

**Model:** Sonnet.

### 4. Options menu command

- A `workbench.show-tool-options` command opens the focused tool window's ⋮
  menu below its button. It is unavailable unless a tool window has focus.
- The menu takes focus and returns it on dismissal, as the row context menu
  does.
- Bound to Alt+Shift+F10 in the default keymap.
- Tests:
  - The command opens the focused tool window's menu, and keys reach it.
  - It is unavailable when the center has focus.
  - Dismissal returns focus to the tool window.
- Review: focus the explorer, press Alt+Shift+F10, choose Auto-Reveal Active
  File with the keyboard, and check that focus returns to the explorer.

**Implementation context:**
- `src/app/product/surface_menu.rs` `show_context_menu` (the
  `workbench.show-context-menu` pattern) and `stripes.rs` `open_tool_menu`.
- The anchor is the `tool-options-{id}` button's bounds, tracked like the
  tree's `selected_bounds`.
- Default binding in `src/app/commands/keymaps/presets.rs`, beside Shift+F10.

**Model:** Sonnet.
