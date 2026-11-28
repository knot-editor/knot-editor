# D084 — Project selector

Status: 🚧 planned. Source: [roadmap D084](../roadmap.md). Builds on
[projects](../architecture/workbench-and-lifecycle.md#projects) and
[extension transient interactions](../architecture/semantic-ui.md#extension-transient-interactions).

## Outcome

Projects stop being a sidebar tool. You reach them through one picker, opened
from the toolbar's project widget or a key, and every project has a color.
That is how IntelliJ treats projects; Zed and VS Code use the same
picker-first shape.

- **Projects…** (`projects.open`, `cmd-alt-o`): a centered picker in two
  sections.
  - **Open** lists projects that have a window, in window order, with the
    current one marked. Enter focuses that project's window. On the current
    project, Enter closes the picker.
  - **Recent** lists every other project, by recency. Enter switches this
    window to the chosen project (suspend and restore).
  - A trailing row without a section label, **Open Folder…**, opens a folder
    chooser. Opening a folder creates a project, so the picker needs no "New
    project" row.
- `cmd-enter` opens the highlighted project in a new window, or focuses its
  window if it is open.
- → (when the caret is at the end of the query) or `cmd-k` shows the
  highlighted row's actions in place. ← or Esc goes back. The actions are:
  - the default action: Open in This Window, or Focus Window for an open
    project
  - Open in New Window
  - Rename
  - Change Color
  - Forget
- A project whose roots no longer exist is marked *missing*. Enter on it asks
  whether to forget it.
- Every project has one of ten colors. A project with no explicit color gets
  one from a stable hash of its ID. Change Color opens a picker that previews
  each color on the project's badge as you move through the list.
- A colored badge with one or two initials of the display name shows on each
  picker row and on the toolbar widget, which stays where it is today and
  opens Projects… when clicked.
- The window title becomes `<project> — <active tab>`. With no project it is
  `<active tab>`, and with neither it is "Knot".
- Palette commands besides Projects…:
  - Open Project in New Window
  - Rename Current Project…
  - Change Current Project Color…
  - Forget Project…
  - Open Containing Repository as Project
  - Developer: Copy Projects Record
- The Projects tool, its tree, Show and Hide Projects, Switch Project…, and
  Refresh Projects are removed. That also removes the problem D204 described.

## Design

### Picker API (native, generic)

- **Sections.** `showPicker({ sections: [{ id, label? }] })`, and each item
  names its `section`.
  - Rows group by section in the declared order, and matching and ranking
    happen inside each section.
  - A section with no matches is hidden. Headers can't be selected and the
    highlight skips them.
  - A section without a label just starts a new group with no header.
  - An item that names no section belongs to the first section.
  - Sections and tabs combine: tabs filter rows, then the remaining rows
    group by section.
  - With `onQuery`, the rows come back in order already, and the picker
    inserts a header wherever the section changes.
- **Leading badge.** An item can carry `badge: { text, color }`, the
  initials pill that `CompositeBadge` already paints in toolbars. A badge
  replaces the item's icon.
- **Alternate accept.** The new native command `picker.accept-alternate`
  (`cmd-enter` in the `picker` view) settles the picker as
  `{ kind: "selected", id, alternate: true }`. A picker without alternate
  handling treats it like Enter.
- **Actions.**
  - The picker declares `actions: [{ id, label, icon? }]`, and each item
    lists the action IDs it offers, in order, starting with its default.
  - The new native command `picker.show-actions` (`cmd-k`, and → when the
    caret is at the end of the query) replaces the rows with the highlighted
    item's actions, filtered by a fresh query, and the field's placeholder
    names the item. ← on an empty query, or Esc, returns to the rows with
    the earlier query and highlight.
  - Choosing an action settles the picker as `{ kind: "action", id, action }`.
    Enter on a row is still a plain `selected`. Rows that offer actions show
    a "→" hint.
  - `picker.run-action { action }` runs an action on the highlighted row
    directly, so a package or a user can bind a key to one.
- **Key routing.** Every extension picker resolves keys through the `picker`
  view, not only pickers with tabs, so the new commands and any package
  bindings apply there. Enter, arrows, and typing stay with the picker's own
  key handling when nothing claims them.
- Because an action closes the picker, the package runs its input or
  confirmation afterwards with the picker closed, then reopens the picker
  with `query` set to the earlier query. A window still holds one transient
  at a time.

### Chrome

- **Theme colors.** Ten keys, `project.color0` through `project.color9`, with
  light and dark defaults. The keys promise no particular hue, so a theme can
  choose any ten.
- **Status item badge.** `StatusItemOptions.badge: { text, color }` paints
  the same pill before the item's text. The projects widget uses it in the
  toolbar.
- **Window title.** `windows.setTitle(text | null, { window })` stores a
  per-window title prefix, owned by the calling lifecycle and cleared when
  that lifecycle tears down. The window composes the title from the prefix,
  " — ", and the active tab's title, leaving out whichever part is missing.
  It falls back to "Knot". The host knows nothing about projects.

### Projects package

- The registry record gains an optional `color` (an index from 0 to 9). The
  default color and the initials are pure functions in `registry.ts`. The
  initials come from the first letter of each of the first two words of the
  display name (split on spaces, `-`, `_`, `.`), or the first two letters
  when the name is a single word, uppercased.
- Picker rows come from pure functions over the registry, the window
  bindings, the open windows, and a missing-roots set, which `files.stat`
  computes when the picker opens. Recency uses `history.order`, and opening a
  project records it.
- The actions map onto the existing `switchTo` options. Open in This Window is
  the default replace. Open in New Window and Focus Window use
  `origin: "keep"`. Forget is today's Remove, with its confirmation about
  discarded suspended text unchanged.
- The package calls `windows.setTitle` and updates the widget from the same
  sync that runs today on binding and registry changes.
- Change Color is a picker over the ten colors. Each row's badge shows the
  project's initials in that color, and `onHighlight` previews the
  highlighted color on the toolbar widget. Dismissing restores the earlier
  color.

## Exclusions

- No tinted toolbar background. Only the widget badge is colored.
- No `projects` contract. The start surface (D061) adds one when it needs to
  list projects.
- No hint about how many unsaved documents a suspended project holds; Forget
  still says how many it discards.
- No window-title template setting, dirty marker, or represented file.
- No anchored dropdown. The picker stays centered.
- No project groups.

## Deferred

- Whether Search Everywhere adopts actions (open to the side, reveal, copy
  path) and sections. The API is built for it, but adopting them is separate
  work.

## Checkpoints

### 1. Picker sections and badges ✅ (pending review gate)

Deliverables:
- `sections` on extension pickers, local and `onQuery`, with tabs.
- `badge` on picker items.
- Header rows that the highlight skips.
- The API documented in `docs/extension-api/ui.md` and `knot.d.ts`, and the
  [semantic UI](../architecture/semantic-ui.md#extension-transient-interactions)
  reference updated.

Implementation context:
- `crates/knot-protocol/src/lib.rs`: add `PickerSection`, and `section` and
  `badge` on `PickerItem`, and `sections` wherever the picker request carries
  `tabs`.
- `src/app/picker.rs`:
  - `refilter` groups matched entries by section and keeps per-section
    ranking.
  - `move_selection` skips headers.
  - `picker_row` paints the badge in place of the icon, mirroring the
    composite toolbar badge in `src/app/layout_view.rs`.
  - Add a header row element.
  - Unit tests sit beside the existing matching tests in the same file.
- `src/app/extensions/host/handlers.rs` `show_picker`: pass sections through.
- `crates/knot-host/src/js/knot.ts` and `knot.d.ts`: the options and types.
- `src/app/product/tests/transient.rs`: an extension picker with sections and
  tabs, matching inside sections, and empty sections hidden.

Validation: `just check`.

Review gate: a `Try:` command in `post-init.js` opens a sectioned, badged
picker, and you check its look and keyboard movement.

### 2. Picker alternate accept and actions

Deliverables:
- `picker.accept-alternate`, `picker.show-actions`, and `picker.run-action`.
- Item `actions` and the in-place action list with back navigation.
- The `alternate` and `action` results.
- Every extension picker routed through the `picker` view.
- The Knot preset binds `cmd-enter`, `cmd-k`, and `right`. `right` only
  applies when the caret is at the end of the query; otherwise the field
  moves the caret.
- Docs as in checkpoint 1, plus [keymaps](../architecture/commands.md#picker-tabs)
  (rename that section to cover picker keys in general).

Implementation context:
- `crates/knot-protocol/src/lib.rs`: `PickerAction`, `actions` on the picker
  request and on `PickerItem`, and `PickerResult::Selected { alternate }` and
  `PickerResult::Action`.
- `src/app/picker.rs`:
  - an actions mode (the highlighted entry plus its own query and
    highlight) that keeps the main list's query and highlight to restore
  - `PickerEvent` gains the variants for alternate accept and actions
- `src/app/product/commands.rs`: the three commands beside `picker_next_tab`.
- `src/app/commands/keymaps/presets.rs`: the bindings beside the Tab binding.
- `src/app/product/key_routing.rs`: route every extension picker through the
  `picker` view, not only pickers with tabs. Typing, Enter, and arrows that
  nothing claims fall back to `Picker::key_down`.
- `src/app/product/tests/transient.rs` and `extension_api.rs`: settling with
  alternate and with an action, back navigation, `run-action`, the rule that
  → only applies at the end of the query, and a picker without actions
  ignoring these keys.

Validation: `just check`.

Review gate: a `Try:` command exercises the action list, alternate accept,
and → at the end of the query and elsewhere in it.

### 3. Project colors, status item badge, and window title

Deliverables:
- Theme keys `project.color0` through `project.color9`.
- `badge` on status items, painted in the toolbar and the status bar.
- `windows.setTitle` and the native title composition.
- Docs:
  [workbench](../architecture/workbench-and-lifecycle.md) (the toolbar and
  window title), the themes guide's color key list, and the extension API
  docs for status items and windows.

Implementation context:
- `crates/knot-model/src/theme.rs`: ten keys in the color macro.
- `crates/knot-model/src/status_bar.rs`: `StatusItem.badge`, and its tests.
- `src/app/product/render.rs`:
  - `render_toolbar_row` and `render_status_bar` paint the badge
  - replace the fixed `set_window_title("Knot")` with the composed title
- The per-window title prefix lives in window state, keyed by lifecycle and
  cleared in the shared lifecycle teardown.
- The handler sits beside the other `windows.*` handlers in
  `src/app/extensions/host/handlers.rs`, with the JS side in `knot.ts` and
  `knot.d.ts`.
- Tests:
  - `src/app/product/tests/status_bar.rs` for the badge
  - a product test for title composition: prefix and tab, prefix only, tab
    only, neither, and teardown clearing the prefix

Validation: `just check`.

Review gate: a `Try:` command sets a title prefix and a badged toolbar item,
and you check them in Mission Control and the Window menu.

### 4. Projects picker replaces the Projects tool

Deliverables:
- In `@knot/projects`:
  - `projects.open` with the sections, rows, actions, alternate accept,
    missing handling, and Open Folder… row described above, bound to
    `cmd-alt-o`
  - project colors, initials, and Change Color with preview
  - the toolbar widget badge
  - the window title
  - the companion commands
- Removed: the tree, the tool, `projects.show`, `projects.hide`,
  `projects.select`, `projects.switch`, and `projects.refresh`. Remove
  becomes Forget.
- Docs: [projects](../architecture/workbench-and-lifecycle.md#projects),
  [bundled project registry](../decisions/bundled-packages.md#bundled-project-registry),
  and `docs/settings.md` if it names the tool. Record the decisions: a picker
  rather than a tool, colors as theme keys, and the title composed natively
  from an extension prefix.

Implementation context:
- `extensions/@knot/projects/src/`:
  - Replace `tree.ts` with `picker.ts` (pure row and action building plus
    the command).
  - `commands.ts` loses `pickProject` and the tree commands and gains the
    companion commands.
  - `toolbar.ts` adds the badge and calls `windows.setTitle` in `sync`.
  - `registry.ts` gains `color`, `defaultColor`, and `initials`.
  - `state.ts` loses `view` and `refreshTree`.
  - `extension.ts` stops calling `registerTree`.
- Tests: replace `test/tree.test.ts` with `test/picker.test.ts`, update
  `test/commands.test.ts` and `test/toolbar.test.ts`, and add registry tests
  for colors and initials.
- `crates/knot-ext-workbench/tests/workbench/projects.rs` and
  `project_sessions.rs`: drive the picker instead of the tree and the old
  commands. Cover switching in place, alternate accept, focusing an open
  project, and forgetting through an action.
- Check `rg 'builtin.projects|projects\.(select|switch|show|hide|refresh)'`
  over `src`, `crates`, `extensions`, and `docs` for leftovers, including
  tool-layout tests and presets.

Validation: `just check`.

Review gate: `Try:` commands set up a few projects, one with missing roots
and some open in other windows. You exercise the picker, actions, colors,
title, and widget in the real app.
