# Git UI polish

Git stays clear in a workspace with several repositories, its menus share one
navigable picker, and slow operations show that they are running.

- The current-branch item says which repository it describes when the
  workspace has several, and push, pull, and fetch name the repository they
  run on.
- Git's palette commands ask which repository to act on in a multi-repo
  workspace, the current one first; the Git menu is one repository's actions
  and branches in sections, with the repository list one level up.
- The picker gains nested lists of any depth: a row can open a list of its
  own in place, and ← goes back.
- A control that started a command shows a spinner until it finishes, and the
  other actions on the same row, toolbar, or controls row are disabled, in
  their context menus too. Git's actions finish once the status view shows
  their result.

Context: [version control](../architecture/version-control.md),
[semantic UI](../architecture/semantic-ui.md) (pickers, trees, row actions),
[commands](../architecture/commands.md), [D200](../roadmap.md) for
non-blocking progress of long tasks, which this plan does not cover.

## Design

### Repository naming

A window is *multi-repo* when its roots contain more than one repository,
nested ones included. There:

- `vcs.ref` shows `repo › branch`, where `repo` is the repository folder's
  name. Its tooltip always carries the repository path, in single-repo
  workspaces too.
- Fetch, pull, and push name the repository in their busy label ("Pushing
  knot…") and their notice ("Pushed knot to origin."), and the remote picker's
  title names it.

A single-repo workspace looks as it does today, apart from the tooltip.

### Nested picker lists

A picker shows one list at a time on a stack of levels. Any row of any level
may open another level, to any depth.

- `PickerItem.opens: true` marks a row that opens a level; it shows a `›` at
  the right.
- `PickerOptions.onOpen(path)` answers the level to show, where `path` is the
  IDs of the rows opened from the top, the last one being the row just
  opened. A level is `{ title, items | onQuery, sections?, actions?, tabs? }`,
  the same row options the top level takes; its rows may open further levels.
- Enter or → on an opening row pushes its level in place, under a fresh query,
  with no new window and no flash. ← on an empty query, or Esc, pops one level
  and restores that level's query and highlight; Esc at the top level
  dismisses. The Cmd+K action list is one more level on the same stack and
  behaves as today.
- Settling reports where it happened: `{ kind: "selected", id, path }` and
  `{ kind: "action", id, action, query, path }`, `path` empty at the top
  level.
- `PickerOptions.path` opens those levels when the picker shows, so a caller
  can start deep and still let ← climb.
- `onHighlight(id, path)` reports the level of the highlighted row.

### Git pickers

Rows are things (repositories, branches): Enter does the obvious thing with
the row, and Cmd+K on a branch lists what else can be done with it.

- **Repository list**: one row per repository of the window's roots, as
  `name  branch ↑↓`, with the path as detail. The current repository (the
  focused editor's file's, else the first root's) is first and highlighted.
  It shows only in a multi-repo window.
- **Repository menu**: titled with the repository in a multi-repo window, in
  three sections: Actions (Pull, Push, Fetch, New Branch…, Stash…), Local
  Branches (the current one first, marked "current"), and Remote Branches.
  Enter on an action runs it; Enter on a branch checks it out; Cmd+K on a
  branch lists Checkout, Rename…, Delete, and Merge into Current. Stash… opens
  its choices as a nested level rather than a second picker.
- **Entry points**:
  - Clicking `vcs.ref` opens its repository's menu, with the repository list
    above it in a multi-repo window (`path: [repository]`).
  - `Git: Menu` opens the repository list; Enter on a repository opens its
    menu as a nested level. A single-repo window opens the menu directly.
  - Every other palette Git command (Push, Pull, Fetch, Checkout Branch, New
    Branch, Rename Branch, Delete Branch, the stash commands) opens the
    repository list titled with the command, and Enter runs the command on
    the chosen repository. Its rows open nothing and offer no actions. A
    single-repo window runs the command directly.
  - A command given a `repository` argument (the changes view, the hunk
    toolbar, `vcs.ref`) never asks.
- Rename Branch and Delete Branch from the palette stay as commands; after
  the repository they pick the branch as today.

### Running state

The native surface that starts a command marks it running until the command's
completion resolves. Packages declare nothing.

- Controls are grouped by owner: a tree row, a hunk toolbar (any editor-zone
  or popover toolbar), or a layout's controls member. While a command started
  from an owner runs, the control that started it shows a spinner in place of
  its icon (a button without an icon shows one beside its label) and ignores
  clicks, and the owner's other controls are disabled. Checkboxes in a
  controls member can therefore be disabled.
- The tree row's context menu follows the row: the running entry shows the
  spinner and is disabled, and the row's other actions are disabled.
  Starting from the menu marks the row's inline control the same way.
  Keyboard action focus skips disabled actions.
- A row's running state is keyed by its stable row ID, so it survives
  invalidations; it ends when the command completes even if the row moved or
  went away.
- Commands from the palette, keys, or menus outside an owner show nothing.

### Git actions finish with their result

`vcs`'s `changed(backend, repository)` resolves once the repository's status,
baselines, and ref have been pulled again and handed to their views. Git's
actions that change the repository (stage, unstage, discard, the hunk
actions, commit, checkout, stash, branch operations, pull, push, fetch) call
it after `git` exits and await it, so the spinner lasts until the change shows.
The file watches keep reporting changes made outside Knot.

## Exclusions

- Progress for long tasks outside a control (indexing, package installs):
  D200.
- Cancelling a running Git command.
- Repository rows in the changes view or other repository-aware surfaces
  beyond the ones above.
- Nested lists in the project selector or other existing pickers.

## Deferred

- Whether a deep `PickerOptions.path` shows the levels above it as a
  breadcrumb in the title.

## Checkpoints

### 1. Repository naming ✅ (pending review gate)

Deliverables: the multi-repo `vcs.ref` label and tooltip, and the repository
named in fetch, pull, and push labels, notices, and the remote picker title.

**Implementation context**: `extensions/@knot/vcs/src/ref.ts` (`show` computes
the label per window; the window's roots and the repository URI are already
there), `extensions/@knot/git/src/remotes.ts` (`remote`, `push`). A shared
helper answers whether a window is multi-repo and a repository's display name;
`extensions/@knot/git/src/operation.ts` (`repositoryFor`, `repositories`)
finds repositories under a root. Tests: `crates/knot-ext-vcs/tests/vcs/ref.rs`,
`remotes.rs`, and package tests under `extensions/@knot/git/test`.

Validation: two-repo and single-repo cases for the label, tooltip, labels, and
notices; `just check`.

Review gate: run `Try:` commands that open a two-repo workspace and push and
pull.

### 2. Nested picker lists

Deliverables: `opens`, `onOpen(path)`, level stack navigation, `path` on
results, `PickerOptions.path`, and `onHighlight(id, path)`, typed in
`knot.d.ts` and documented in the semantic UI reference.

**Implementation context**: `src/app/picker.rs` already sets rows aside for
the Cmd+K list (`SavedRows`, `in_actions`, `show_actions`); generalize that to
a stack of levels of which the action list is one. `src/app/picker_queries.rs`
for `onQuery` levels, `src/app/transient.rs` for showing and settling,
`crates/knot-protocol/src/lib.rs` for the transport types, the picker handler
in `src/app/extensions/host/handlers.rs`, and
`crates/knot-host/src/js/bootstrap.ts` / `knot.d.ts` for the API, where
`onOpen` is a callback like `onQuery`. Mirror the existing picker tests in
`src/app/product/tests` and `scripts/extensions/testing`.

Validation: three-level navigation with items and `onQuery` levels, ← and Esc
restoring query and highlight, action lists inside a nested level, results
carrying `path`, a deep initial `path`; `just check`.

Review gate: `Try:` commands opening a three-level picker.

### 3. Git pickers

Deliverables: the repository list, the sectioned repository menu with branch
actions and the nested Stash… level, and the entry points above.

**Implementation context**: `extensions/@knot/git/src/menu.ts` (the menu, the
`act` registration, `branchItems`), `branches.ts`, `stash.ts` (or wherever the
stash picker lives), `operation.ts` (`repositoryFor` becomes the repository
list in a multi-repo window when no `repository` argument is given),
`extensions/@knot/git/src/ref.ts` (the click's command arguments). Update the
Git sections of `docs/architecture/version-control.md`. Tests:
`crates/knot-ext-vcs/tests/vcs/branches.rs`, `stash.rs`, `remotes.rs`, and
package tests.

Validation: single-repo and two-repo entry points, Enter and Cmd+K on branch
rows, the stash level, ← from a menu opened by `vcs.ref`; `just check`.

Review gate: `Try:` commands over a two-repo workspace.

### 4. Running state

Deliverables: the per-owner running state on controls members (buttons and
checkboxes), tree rows and their context menus, and editor-zone and popover
toolbars, with spinners and disabled siblings.

**Implementation context**: command completion is the
`tokio::sync::oneshot::Receiver<CommandOutcome>` in `src/app/mod.rs`, reached
through `dispatch_command` in `src/app/product.rs`. Owners:
`src/app/view_controls.rs` (gpui-component `Button::loading`, `Checkbox`
disabled), `src/app/tree_view.rs` (row actions, action focus) and
`src/app/context_menu.rs`, and the toolbar paths `run_toolbar_command`,
`run_layout_command`, and `run_popover_command` in `src/app/product.rs` with
`src/app/composite_view.rs`. The spinner is the `vcs.busy`-style
`loader-circle` glyph rotating with a gpui animation. Document the behavior in
the semantic UI reference.

Validation: product tests that a slow command marks its control and disables
its siblings, that the context menu reflects it both ways, that state ends on
completion, failure, and a removed row; `just check`.

Review gate: `Try:` commands registering a slow command on a tree row, a
controls member, and a toolbar.

### 5. Git actions finish with their result

Deliverables: `changed` resolving after the views have the new state, and
Git's repository-changing actions awaiting it.

**Implementation context**: `extensions/@knot/vcs/src/contract.ts` (`changed`)
and its handler in `extensions/@knot/vcs/src` (the status refresh in
`changes.ts`, baselines, and `ref.ts`'s `refresh`), the Git actions in
`extensions/@knot/git/src/actions.ts`, `remotes.ts`, `menu.ts`, `branches.ts`,
the stash code, and the hunk commands registered in `main.ts`. Update the
freshness paragraph of `docs/architecture/version-control.md`.

Validation: a test that `changed` resolves after the changes view shows the
new group membership, and that staging from a row keeps its spinner until
then; `just check`.

Review gate: stage a file and a hunk in a slow repository and watch the
spinner hold until the row moves.
