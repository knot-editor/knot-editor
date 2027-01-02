# D177: Multi-select in trees

Roadmap item: [D177](../roadmap.md). References:
[semantic UI](../architecture/semantic-ui.md#extension-trees),
[commands](../architecture/commands.md#file-commands),
[UI guide](../extension-api/ui.md#activation-selection-and-editing-in-trees).

## Outcome

Every tree selects several rows with the platform's usual gestures, and every
action that makes sense on several rows acts on all of them:

| Tree | On several rows |
|---|---|
| Explorer | Delete, Cut, Copy, drag, open, copy paths |
| Changes | Stage, Unstage, Discard, Show Diff, open, copy paths |
| Log commits | Copy Commit Hashes, merged details |
| Log files | Show Diff, copy paths |
| Bookmarks | Remove, also on the Delete key |
| Notifications | Dismiss, also on the Delete key |
| Outline, Welcome | Single selection: their rows have no actions |

## Design

**Selection.** A tree holds a set of selected rows, a *lead* (the row the
keyboard is on), and an *anchor* (where a range starts). Rows that are not
`selectable` are never in it. Multi-select is the default; a registration opts
out with `selection: "single"`.

**Gestures**, as in native macOS and Windows lists:

- Click selects one row and activates it. Cmd-click (Ctrl elsewhere) toggles a
  row, Shift-click selects the range from the anchor; neither activates,
  expands, or collapses.
- Pressing on a row of a multiple selection keeps it, so it can be dragged;
  releasing without a drag selects that row alone.
- Shift with Up, Down, Home, or End extends the range; without Shift the
  selection becomes one row. Cmd/Ctrl-A selects every loaded visible row.
- Windows and Linux also have Ctrl-Shift-click (add a range), Ctrl-arrows (move
  the lead only), and Ctrl-Space (toggle the lead).
- Right-click inside the selection keeps it, outside selects that row. A click
  on the empty space clears it. Escape keeps its current meaning.
- Speed search and `reveal` select one row.
- Enter activates a lone row as today. With several, it runs the tree's
  `openSelection` command if it declares one, else nothing.

**API.** `workbench.treeSelection()` replaces `selectedTreeItem()` and returns
`{ lead, ids }`, with `ids` in display order. `onDidChangeSelection` reports the
same pair. One call for both means a handler cannot overlook the other rows.

**Actions.** `TreeAction.multiple` marks an action that takes several rows. Its
command always receives an array of the rows' `arguments`, even for one row.
The menu of a multiple selection shows only the `multiple` actions whose command
every selected row has. A row's button acts on its own row only.

**Resources.** `CommandContext.resources` lists the resources of all selected
rows. `resource` is null when several are selected, so a command that knows
only one file is unavailable rather than acting on one of them. A
`resource:<kind>` condition holds when every resource is of that kind. Items of
the `resource` menu take `multiple` too.

**Nested rows.** When a folder and something inside it are both selected, file
and version control actions use only the folder.

**Show Diff on several files** opens one diff, on the first file, whose
next/previous steps visit only the selected files in display order.

**Log details of several commits**, as in IntelliJ: one merged file list and
all the messages. A file changed by several selected commits appears once; its
diff runs from before the oldest of them to after the newest, with that range in
the title. With gaps in the selection, this includes changes of unselected
commits in between, which is accepted. Above 100 commits the details only say
how many are selected, since each one costs a Git call.

## Excluded

- Cherry-pick, revert, and other commit actions: D305, on top of this.
- A stacked diff of several files: D232.
- Paste, Rename, New File, and New Folder on several rows: unavailable.

## Checkpoints

### 1. 🚧 Selection model

- Lead, anchor, and selected set in `TreeState`, with single mode.
- Transitions for replace, toggle, range, add range, move lead, select all, and
  clear; keyboard handling for the keys above.
- A refresh keeps missing rows and restores them when they return, as the single
  selection does today. Collapsing a folder drops its hidden rows from the
  selection and moves the lead to the folder, which is selected if nothing else
  is. An unselectable folder takes neither.
- `SelectionChanged` carries lead and IDs, reported once per change.
- `reveal` of an unselectable row scrolls to it and leaves the selection.
- `TreeView` keeps every tree in single mode until checkpoint 3 paints and
  gestures several rows.

**Implementation context:** `crates/knot-model/src/tree.rs` (`selected`,
`reported_selection`, `report_selection`, `select`), `tree/keyboard.rs`
(`key_down`, `activate`, `select_edge`, `clear_selection`), `tree/rows.rs`
(`selectable`, `position`); tests in `tree/tests.rs`. Platform differences come
in as a parameter, so both are tested on any host.

**Validation:** model tests for each transition, ranges across unselectable
rows, refresh, collapse, paging, and single mode.

**Review gate:** code review; single-row behavior is unchanged in the app.

**Model:** Opus; subtle state transitions everything else relies on.

### 2. Selection API

- `treeSelection()`, the new `onDidChangeSelection` payload, and
  `selection: "single"`, set by Outline and Welcome; it takes effect in
  checkpoint 3.
- Remove `selectedTreeItem()` and move its callers. Until their checkpoints,
  explorer and Changes commands are unavailable with several rows.

**Implementation context:** `selected_tree_item` in
`src/app/extensions/host/handlers/commands.rs`, `contextual_selected_tree_item`
in `host/commands.rs`, the `SelectionChanged` arm in `host/views.rs`; the
facade in `crates/knot-host/src/js/knot/{windows,views}.d.ts`, `knot.ts`, and
`bootstrap/{commands,views}.ts`; callers `explorer/src/actions.ts` (`rowFor`),
`vcs/src/changes.ts` (`stageSelected`), and `vcs/src/log.ts` (`follow`).

**Validation:** host tests in `engine/tests/trees.rs`, product tests in
`extension_api.rs` and `tree_selection.rs`, package tests.

**Review gate:** code review of the API declarations.

**Model:** Sonnet; mechanical, along an existing path.

### 3. Gestures and painting

- Trees select several rows unless registered with `selection: "single"`.
- Mouse gestures, selection on release, and the click on empty space.
- Every selected row paints selected; the lead is marked when several are.
- Cmd/Ctrl-A reaches a focused tree, past the editor's Select All binding.

**Implementation context:** the `on_click` and `on_mouse_down` handlers, `render`
(`is_selected`), `selected_bounds`, and `handle_command` in
`src/app/tree_view.rs`; row styles in `tree_view/style.rs`. `row_hooks` in
`tree_view/drag.rs` must keep starting drags.

**Validation:** view tests in `tree_view/tests.rs` for each gesture, including
press then drag and press then release.

**Review gate:** try the gestures in the explorer, bookmarks, and the log.

**Model:** Opus; press, release, and drag interact.

### 4. Actions on several rows

- `TreeAction.multiple`, the array argument, the common-action menu, and
  `openSelection` on the view registration.
- A multiple action shows its rows running until it completes.
- Bookmarks: Remove takes several, with a Delete key binding. Notifications:
  Dismiss likewise.

**Implementation context:** `TreeAction` in `crates/knot-protocol/src/lib.rs`;
`actions_for_row`, `invoke_action`, and `running` in `tree/keyboard.rs`;
`open_context_menu` and `action_menu` in `src/app/tree_view.rs`; `views.d.ts`;
`bookmarks/src/{rows,extension}.ts` (the picker and gutter also call
`bookmarks.remove`), `notifications/src/{rows,extension}.ts`. Delete bindings
mirror the explorer's in `explorer/src/actions.ts`.

**Validation:** model tests for the common actions and arguments; menu tests in
`tree_context_menu.rs` and `tree_running.rs`; package tests.

**Review gate:** remove several bookmarks and dismiss several notifications, by
menu and key.

**Model:** Opus; defines the contract the packages use.

### 5. Resources of several rows

- `CommandContext.resources`, null `resource` for several, `resource:`
  conditions, and `multiple` on menu items.
- Copy Path, Copy Relative Path, and Copy Name write one line per resource.

**Implementation context:** `target_resource`, `with_resource`, and
`capture_row_target` in `src/app/product.rs`; `selected_resource` in
`tree_view.rs` and `workbench.rs`; `copy_path` and its siblings in
`src/app/product/commands.rs`; `knot_model::commands::resource`;
`MenuItemOptions` in `chrome.d.ts`; `RESOURCE_ITEMS` in `chrome/src/menus.ts`.

**Validation:** model tests for conditions; product tests for the three commands
and the filtered menu.

**Review gate:** copy the paths of several explorer rows; Reveal is not offered.

**Model:** Sonnet; contained once checkpoint 4 exists.

### 6. Explorer commands

- Delete (one confirmation naming the count), Cut, and Copy on the selection,
  without nested rows and refusing roots; Enter opens every selected file.
- Paste puts all taken items in one folder. A failing item is reported and the
  rest continue. The result ends up selected where possible, else its last item.

**Implementation context:** `rowFor` and `remove` in `explorer/src/actions.ts`;
`take`, `paste`, and `transfer` in `clipboard.ts`; `state.taken` in `state.ts`;
`menuActions` in `rows.ts`; `openRow` in `commands.ts`. The nested-row helper
goes in `extensions/lib/tree/src`, as Changes needs it too.

**Validation:** package tests for each command, nesting, roots, and partial
failure; the cross-crate cases in
`crates/knot-ext-workbench/tests/workbench/explorer.rs`.

**Review gate:** delete, and cut and paste, a mix of files and folders.

**Model:** Sonnet; package code over settled APIs.

### 7. Dragging several rows

- Dragging a selected row drags the whole selection if every row is
  `draggable`; dragging another row selects it first. The label shows the count.
- `TreeDrop.source` becomes `sources`; a row being dragged is no target.
- The editor area opens every file, the split being made once; other apps
  receive every file.
- The explorer moves or copies all of them.

**Implementation context:** `TreeDrag`, `external_payload`, `row_hooks`, and
`drop_on` in `src/app/tree_view/drag.rs`; the `TreeDrag` targets of the editor
area in `src/app/product/render.rs`; `TreeDrop` in `views.d.ts`; `drop` in
`explorer/src/clipboard.ts`. `FileDragPaths` already takes several paths.

**Validation:** `tree_drag.rs`, drag view tests, and explorer package tests.

**Review gate:** drag several files to a folder, the editor area, and Finder.

**Model:** Opus; native drags and split targets.

### 8. Changes: stage and discard

- Backend actions declare `multiple`; Stage, Unstage, and Discard take several
  files and folders, in one Git call per repository and one confirmation.
- The stage and unstage keys act on the selection.

**Implementation context:** the group action schema in `vcs/src/contract.ts`
and its copy `git/src/vcs.d.ts`; `backendActions` in `vcs/src/rows.ts`;
`stageSelected` in `vcs/src/changes.ts`; `registerActions` and `listed` in
`git/src/actions.ts`; action lists in `git/src/status.ts`. Group headers call the
same commands through "All" actions.

**Validation:** package tests for mixed files and folders, several
repositories, and a selection spanning groups.

**Review gate:** stage, unstage, and discard several files.

**Model:** Sonnet; follows checkpoint 4's contract.

### 9. Show Diff on several files

- Changes and log files: Show Diff and Enter open one diff that steps through
  the selected files. Open File opens every selected file.
- Opening a file by itself steps through its whole group again.

**Implementation context:** `filesBeyond` in `vcs/src/rows.ts`; `stepsOf` and
`reuse` in `filediff.ts` and `commitdiff.ts`; `stepFileChanges` in `changes.ts`
and its counterpart in `log.ts`. The chosen files belong to the open diff's
record and travel with each step.

**Validation:** package tests for step order, both ends, files that left the
group, and a later single open.

**Review gate:** step through three chosen files in Changes and in the log.

**Model:** Opus; two stateful diff owners.

### 10. Log: several commits

- Copy Commit Hashes, one per line, newest first.
- Merged files and messages for the selection, and diffs over a range. A file
  added and later deleted within the selection is left out; renames are
  followed.
- File history tabs preview a diff only for a lone commit; Show Diff on several
  spans their range.

**Implementation context:** `follow`, `showDetails`, `files`, `messageOf`, and
`COPY_HASH` in `vcs/src/log.ts`; `CommitDiffRequest`, `run`, and the open-diff
key in `commitdiff.ts`. `commitDetails` and `textAt` of the backend suffice, so
its contract does not change. Put the merge in its own pure module.

**Validation:** unit tests of the merge (order, renames, add then delete, gaps);
package tests in `vcs/test/log.test.ts` for stale answers and the limit.

**Review gate:** select adjacent and separated commits in the log.

**Model:** Opus; merge semantics and asynchronous details.

### 11. Documentation

- Update `architecture/semantic-ui.md`, `architecture/commands.md`, and
  `extension-api/ui.md`.
- Record in `decisions/semantic-ui.md` the single selection call, the array
  argument, and the null `resource`; drop the D177 mention in
  `decisions/bundled-packages.md`.
- Remove D177 from the roadmap, and this plan in a final commit.

**Implementation context:** ownership in [docs/README.md](../README.md).

**Validation:** `just check`.

**Review gate:** documentation review.

**Model:** Sonnet; documentation only.

## Release notes

- Select several rows in the explorer, Changes, log, bookmarks, and
  notifications, and act on them together.
- Drag several files at once to a folder, the editor, or another application.
- Select several commits in the log to see their combined changes.
