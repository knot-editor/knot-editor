# D262 — Open Recent as a tabbed picker

Source: [roadmap D262](../roadmap.md#workspace-projects-and-files).

## Outcome

Open Recent looks like Search Everywhere: every row has the file icon, the
name, and its directory. It has two tabs, **This Project** (files under the
window's roots) and **All Projects** (every recent file). Cmd-E opens it on This
Project and cmd-shift-E on All Projects. Today it is a plain picker whose rows
for files outside the window's roots have no icon.

## Design

- Recent stays apart from Search Everywhere, whose Buffers and Files tabs
  already list recent entries first.
- `workspace.open-recent` shows the picker with `tabs` `project` and `all`,
  and takes a `tab` argument that picks the initial tab, as `searchEverywhere`
  does with `requestedTab`. A second command, `workspace.open-recent-all`,
  runs it with `tab: "all"` so it can have its own key and palette entry.
- Rows come from `rowFor`, which gives every row `icon: { file: name }`. A
  recent file outside the roots is a hit with its parent directory as the
  description, so the two tabs look alike. Rows carry the tab IDs they show
  in: files under a root in both, the others only in All Projects.
- "This project" is files under the window's roots, which `rootOf` already
  decides. The project registry stays out of it.
- Files that no longer exist are still dropped and forgotten.

Excluded: the colored project badge on All Projects rows (D263), and any
filtering by query beyond what the picker already does.

## Checkpoint 1 — The tabbed Open Recent ✅ (review gate pending)

Deliverables: both tabs with icons on every row, the `tab` argument, the
All Projects command, the keymap entries, and the docs.

Implementation context:

- `extensions/@knot/search-everywhere/src/openRecent.ts`: `rowOf` builds the
  outside-root row by hand with no icon; build it with `rowFor` instead and tag
  rows with `tabs`. `recentRows` stays the one place that lists and prunes.
- `extensions/@knot/search-everywhere/src/extension.ts`: `openRecent` passes
  `tabs` and `initialTab` to `workbench.showPicker`; mirror `requestedTab` in
  `searchEverywhere.ts` for the argument. Register the second command beside
  `OPEN_RECENT_COMMAND`.
- Keymap: `src/app/commands/keymaps/presets.rs` binds `secondary-e` to
  `OPEN_RECENT_COMMAND`; add `secondary-shift-e` for the All Projects command
  next to it, with its constant and the list at line 44.
- Docs: `docs/architecture/semantic-ui.md` (the Search Everywhere section near
  line 582) for the picker's description.

Validation:

- `extensions/@knot/search-everywhere/test/openRecent.test.ts`: every row has a
  file icon; the This Project tab lists only files under the roots and All
  Projects lists all, newest first; the argument picks the initial tab; missing
  files are forgotten.
- `crates/knot-ext-workbench/tests/workbench/search_everywhere.rs`: cmd-E and
  cmd-shift-E open the picker on their tabs.
- `just check`.

Review gate: in the app, open files in two projects, then run cmd-E and
cmd-shift-E and compare the rows with Go to File.
