# D178 — Compact folders

Source: [roadmap D178](../roadmap.md). Related:
[bundled explorer](../decisions/bundled-packages.md#bundled-explorer),
[changes view](../decisions/bundled-packages.md#version-control-changes-view),
[extension trees](../architecture/semantic-ui.md#extension-trees),
[crate boundaries](../decisions/platform.md#crate-boundaries).

## Outcome

In the explorer and in the tree layout of the Changes view, a chain of folders
where each folder holds only one folder becomes one row labelled with the
joined path, such as `src/main/java/com/acme`. This is how IntelliJ does it:
the row stands for the deepest folder of the chain, collapsed rows already show
the joined label, and segments can't be clicked separately. One shared
TypeScript library computes the chains for both views, and each view has its
own setting, on by default.

## Design

### Shared source between bundled packages

Bundled packages can't share code today. Each compiles alone from its own
`src/`, and the runtime resolves only `"knot"`, the contract module of a package
it requires, and relative imports inside the package.

The plan adds shared source compiled into each bundled package. Shared code
lives in `extensions/lib/<name>/src/`, which is not a package. A consumer's
tsconfig includes it and sets `rootDir` to `extensions/`, so `tsc` emits
`dist/@knot/<package>/src/…` and `dist/lib/<name>/src/…`. The consumer imports
it by a relative path that resolves the same way at compile time and at
runtime. Every emitted module is a captured source of the package, so the
runtime and the host don't change. Its consequences:
- `knot-bundled`'s build helper fingerprints the library sources a package
  includes.
- A consumer's manifest `main` moves to `dist/@knot/<package>/src/main.js`.
- Each consumer carries its own copy of the library.

This is what a third party gets from its own bundler, so it gives bundled
packages no privileged access. The alternative was runtime library packages:
a library module imported by package name and evaluated in the consumer's
isolate, with emitted declarations for consumers. That is the general
mechanism, but it needs host module resolution, a manifest field, load-order
rules for a package with no main, and a declaration build, and it reopens the
[contracts](../decisions/extension-host.md#extension-contracts) choice against
shared modules. It is the new roadmap item D242, to build as soon as packages
really need shared libraries.

### Compact folders

- **The row is the deepest folder.** Its ID, `resource`, expansion, drop
  target, drag source, context-menu and backend actions, copied paths, and VCS
  colors all refer to the last folder of the chain. Rename edits only the last
  segment. The label joins the segments with `/`, and the icon is the folder
  icon of the first segment's name. Speed search matches the joined label.
- **A chain is what the view shows.** A folder joins its child when that child
  is its only visible entry and is a folder. Roots, repositories, and groups
  never join. In the explorer, ignored folders aren't followed, and with
  `explorer.showIgnored` off, hidden entries don't count. In the Changes view,
  the entries are the group's changed files, so a folder with one changed
  subfolder and no changed files joins it. A folder the backend lists as one
  entry (`foo/`) can end a chain.
- **One library, two sources of entries.** `extensions/lib/tree` follows a
  chain over an async "children of this folder" function and builds the joined
  label. The explorer passes a function backed by `files.list`, and the Changes
  view one over the in-memory group.
- **The explorer detects chains when the parent loads.** When a folder lists its
  children, each directory child that isn't ignored is followed in parallel
  until its chain branches.
- **No API or native change.** Both packages build their rows themselves.
  Reveal still takes an explicit ID path, which the explorer computes.
- **Settings.** `explorer.compactFolders` and `vcs.changes.compactFolders`, both
  booleans defaulting to `true`. Changing one reloads that view's loaded rows.

## Exclusions

- Runtime library packages (D242).
- Per-segment clicking, selection, or actions on a joined row. A chain can be
  split back into its rows as a whole.
- Compacting the Changes view's list layout, which has no folders.
- Following ignored folders in the explorer.

## Deferred

- Remembering split chains across restarts, which needs storage per project.
- Whether one shared setting would serve better than one per view, once both are
  in use.

## Checkpoints

### 1. Shared source and the tree library ✅

`extensions/lib/tree` holds the chain-following function and label
(`compact.ts`) and the shared URI helpers (`uri.ts`), with tests in `just ext`.
The explorer consumes it; the layout is in
[development](../development.md) and the rationale in
[shared source](../decisions/bundled-packages.md#shared-source-between-bundled-packages).
A root never joining is checked at the views, since a chain always starts at
the folder it follows.

### 2. Explorer ✅

`@knot/explorer` joins chains when a folder loads (`chains.ts`), behind
`explorer.compactFolders` ([settings](../settings.md)); the rationale is in the
[bundled explorer](../decisions/bundled-packages.md#bundled-explorer) decision.
Two choices go beyond the design above:
- Reveal lists the folders on a path, so it is async, and a later reveal in a
  window supersedes one still resolving.
- The watcher reloads the row above a chain only when a changed chain folder no
  longer continues the chain as it did, so saving a file below a row doesn't
  reload the folder above it.

### 3. Changes view (implemented; review gate pending)

Deliverables:
- `@knot/vcs` consumes the library the way the explorer does: its tsconfig,
  `main`, and the shared URI helpers in place of its own copies in `rows.ts`.
- `folderChildren` joins chains in the tree layout when
  `vcs.changes.compactFolders` is on. The folder row's ID, `resource`, and
  backend actions carry the deepest folder, so Stage or Discard on a joined row
  acts on that folder's path.
- The setting, defined and observed. Toggling it reloads the view, as
  `vcs.changes.layout` does.
- Docs: rows in `docs/settings.md`, and the tree-layout sentence in
  `docs/architecture/version-control.md` updated.

Validation:
- Package tests in `test/changes.test.ts`:
  - A chain joins.
  - A folder with a changed file of its own doesn't join.
  - A chain can end at a folder the backend lists as one entry.
  - Groups and repositories never join.
  - Nothing joins with the setting off.
- `knot-ext-vcs` changes tests: a joined row appears for a nested change, and a
  backend action on it applies to the deepest folder.

Review gate: in the real app, check joined rows in Unstaged and Staged, staging
a joined folder, and toggling the setting. Use `Try:` commands.

**Implementation context:**
- `extensions/@knot/vcs/tsconfig.json` and `knot.jsonc`.
- `src/rows.ts`: `folderChildren`, `folderItem`, and `childrenOf`.
- `src/changes.ts`: the setting next to `LAYOUT`, passed to `childrenOf`, and
  the `invalidate` observer.
- Tests: `extensions/@knot/vcs/test/changes.test.ts`, and
  `crates/knot-ext-vcs/tests/vcs/changes.rs`.

### 4. Toolbar toggle

A tree view's toolbar buttons can't show a pressed state or change after the
view registers, so the explorer can't offer a button that follows
`explorer.compactFolders`. The header already puts them at the right.

Deliverables:
- `toggled` on a tree action, drawn pressed in `frame_actions_bar` the way a
  composite toolbar button is.
- `ViewRegistration.setActions(actions)`, wired like `setBadge`: `knot.d.ts`,
  `bootstrap.ts`, a host operation, the registration's definition, and the live
  tree views' frame actions.
- The explorer adds a Compact Folders button, pressed while the setting is on.
  It runs a command that flips `explorer.compactFolders` and re-sends its
  actions when the setting changes, wherever the change came from.
- Docs: the extension API guide's tree toolbar text, and the testing host in
  `scripts/extensions/testing/host.ts`.

Validation:
- Rust tree view and dock header tests: a toggled action draws pressed, and
  `setActions` replaces the toolbar of live views and of views that open later.
- Explorer package tests: the button's state follows the setting, from the
  button and from a direct write.

Review gate: in the real app, click the button, flip the setting from the
palette, and check the button follows. Use `Try:` commands if needed.

**Implementation context:**
- `TreeAction` in `crates/knot-protocol/src/lib.rs`, `TreeView::frame_actions_bar`
  and `register_provider` in `src/app/tree_view.rs`.
- `setViewBadge` as the model: `crates/knot-host/src/js/bootstrap.ts`,
  `src/app/extensions/host/handlers.rs`, `src/app/extensions/host.rs`, and
  `src/app/extensions/semantics.rs`.
- Tests: `src/app/tree_view/tests.rs`,
  `src/app/product/tests/dock_header.rs`, and
  `extensions/@knot/explorer/test/explorer.test.ts`.

### 5. Split one chain

Deliverables:
- The explorer keeps, per window, the folders whose chains the user split. A
  folder in that set never joins and never starts a chain, so `chains.ts` and
  `idPath` follow the same rule and reveal respects it.
- "Show Folders Separately" in a joined row's context menu adds every folder of
  its chain to the set and reloads the row above. The top folder of a split
  chain offers "Compact Folders", which removes the chain from the set.
- Splits last for the session. Toggling `explorer.compactFolders` and closing
  the window or changing its workspace clear them.
- Docs: the explorer decision says a chain can be split back into rows, and the
  per-segment exclusion above is reworded to match.

Validation:
- Package tests: splitting one chain leaves the others joined, rejoining, reveal
  below a split chain, and the reset on the setting.
- `knot-ext-workbench` explorer test: Show Folders Separately on a joined row
  shows its folders as separate rows.

Review gate: in the real app, split one of several chains, reveal a file below
it, rejoin it, and toggle the setting. Use `Try:` commands.

**Implementation context:**
- `extensions/@knot/explorer/src`: `chains.ts`, `rows.ts` (`menuActions`,
  `idPath`), `state.ts`, `commands.ts`, and `extension.ts`.
- Tests: `extensions/@knot/explorer/test/explorer.test.ts`, and
  `crates/knot-ext-workbench/tests/workbench/explorer.rs`.

## Finishing

Remove this plan and the roadmap item once all checkpoints land. The design
notes will already be in the docs updated above.
