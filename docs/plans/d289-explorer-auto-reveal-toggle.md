# D289 — Explorer auto-reveal toggle

Status: 🚧 approved, not started. Source: [roadmap D289](../roadmap.md).

## Outcome

- The explorer toolbar ends with a "⋯" button that opens a menu. Its "Auto-Reveal
  Active File" entry shows a checkmark while `explorer.autoReveal` is on, and
  clicking it flips the setting. Compact Folders moves into the same menu, also
  as a checked entry.
- While auto-reveal is off, the toolbar shows a "Reveal in Explorer" button that
  selects the active file once. While auto-reveal is on, the button is hidden.
- Every contributed tree can put frame actions in the same menu.

## Design

Follows IntelliJ's Project view: "Select Opened File" appears only when "Always
Select Opened File" is off, and the toggle sits in the view's options menu.

- **Toolbar overflow menu (native, all trees).** Frame actions marked
  `menuOnly` leave the toolbar. When any exist, a trailing "⋯" toolbar button
  opens a popup menu of them below itself, grouped and ordered as row context
  menus are. The menu uses the same focus, dismissal, disabled-condition, and
  command-event paths as the row context menu, with no row (`invoke_action(None,
  …)`).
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
  keeps New File, New Folder, the conditional Reveal button, and "⋯".

Excluded: a context menu on the pane header or empty tree area; moving other
trees' actions into the menu.

## Checkpoints

### 1. Checked menu rows 🚧

- `MenuRow.checked` and its checkmark gutter in `popup_menu.rs`.
- Tree row context menus check `toggled` actions.
- Tests:
  - A popup-menu test of the checkmark and its gutter.
  - A tree test: a toggled row action opens checked, an untoggled one does not.
- Review: run the tests; no visible change yet.

**Implementation context:**
- `src/app/popup_menu.rs` (`MenuRow`, `content`): mirror the `icons` gutter
  handling, and use a native check icon. Add one to `NATIVE_ICONS` in
  `crates/knot-model/src/icons.rs` if none exists.
- `src/app/tree_view.rs` `open_context_menu`: fill `checked` from
  `action.toggled`.
- Tests go in `src/app/tree_view/tests.rs`.

**Model:** Sonnet.

### 2. Toolbar overflow menu

- `frame_actions_bar` renders non-`menuOnly` frame actions as buttons, then a
  "⋯" button when menu-only ones exist. It opens a `PopupMenu` anchored below
  the button, with checked rows from `toggled`.
- Keyboard action mode reaches the "⋯" button, and Enter opens the menu.
- Update `TreeAction` docs in `knot.d.ts` (`menuOnly` and `toggled` on frame
  actions), and the tree actions section of
  `docs/architecture/semantic-ui.md`.
- Tests:
  - Menu-only frame actions are absent from the bar and present in the menu.
  - An item runs its command with no row.
  - Disabled conditions are respected.
  - Focus returns to the tree on dismissal.
- Review: the implementer writes a `post-init.js` tree with a menu-only toggled
  frame action. Check the "⋯" button, the menu, the checkmark, and keyboard
  access.

**Implementation context:**
- `src/app/tree_view.rs`:
  - `frame_actions_bar` (line ~1259).
  - `open_context_menu` and `menu_groups`: factor the menu-building part so
    frame and row menus share it.
  - `action_focus` indexing for frame actions.
- `src/app/view_layout.rs` `toolbar_button_face` for the "⋯" button. Add a
  native `toolbar.more` icon (`ellipsis`) to `NATIVE_ICONS`.
- Dock-header tests in `src/app/product/tests/dock_header.rs`. The driver
  selectors for frame actions are in `src/app/product/driver/window.rs`.
- `crates/knot-host/src/js/bootstrap.ts` already parses `menuOnly` and
  `toggled`, so no change is needed.

**Model:** Opus (focus and popup lifecycle shared with the row menu).

### 3. Explorer toggle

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
