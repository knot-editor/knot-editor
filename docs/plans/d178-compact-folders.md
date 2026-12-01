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
- Per-segment clicking, selection, or actions on a joined row.
- Compacting the Changes view's list layout, which has no folders.
- Following ignored folders in the explorer.

## Deferred

- Whether one shared setting would serve better than one per view, once both are
  in use.

## Checkpoints

### 1. Shared source and the tree library

Deliverables:

- ✅ `extensions/lib/tree/src/compact.ts` with the chain-following function and the
  joined label, plus its tests.
- ✅ `extensions/lib/tree/src/uri.ts` with the URI helpers that the explorer and
  `@knot/vcs` each duplicate today (`trimmed`, `nameOf`, `parentOf`).
- ✅ The build support: `knot-bundled` fingerprints the `extensions/lib` sources
  that a package's tsconfig includes, and collects them from its `dist` as it
  already collects every emitted module.
- ✅ The explorer becomes the first consumer. Its tsconfig includes the library
  and sets `rootDir` to `extensions/`, `main` moves, and `rows.ts` imports the
  URI helpers from the library instead of defining them. That way, the bundled
  explorer loads a shared module at runtime, and its rows don't change.
- ✅ Docs:
  - A decision entry for shared source in `docs/decisions/bundled-packages.md`
    and its index line.
  - ✅ The layout in the extension development guide that covers bundled
    packages. Check `docs/README.md` for which one.
  - ✅ The `extensions/*` test glob in `scripts/extensions/tsconfig.test.json`
    covers `extensions/lib/*/src` and `test` too. Confirm the library's tests
    run in `just ext`.

Validation:
- Library tests: a chain ending at a branch, at a file, at an empty folder, a
  root never joining, and labels.
- `just ext`, and `just check`. The `knot-ext-workbench` explorer tests pass
  unchanged with the explorer importing the shared module.

Review gate: the mechanism, the layout under `dist`, and the decision text.

**Implementation context:**
- `crates/knot-bundled/src/build.rs` (`compile_packages`: the fingerprint inputs
  per package, and `collect_modules`, which already walks all of `dist`).
- `extensions/@knot/explorer/tsconfig.json` and `knot.jsonc`.
- `scripts/extensions/tsconfig.test.json` (the include globs) and
  `scripts/check-extensions.sh`.

### 2. Explorer

Deliverables:
- `entryItem` builds a joined row for a chain. The listing in `tree.ts` follows
  the chain of each visible directory child through the library, in parallel,
  when `explorer.compactFolders` is on.
- `idPath` becomes async. It lists each ancestor on the path and drops the IDs
  of folders that fold into a deeper row, so reveal, auto-reveal, and `rowFor`
  reach joined rows.
- The watcher reloads the parent row of a chain when any folder of the chain
  changes. For example, a new file in `src/main` splits `src/main/java` back
  into separate rows.
- The setting, defined and observed. Toggling it reloads the loaded rows, as
  `explorer.showIgnored` does.
- Docs: rows in `docs/settings.md`, and the explorer decision updated to say
  compact folders exist.

Validation:
- Package tests: chains (an ignored folder ending a chain, hidden entries with
  `showIgnored` off, the setting off), and `idPath` skipping folded ancestors.
- `knot-ext-workbench` explorer tests:
  - A joined row appears.
  - Reveal selects a file below a chain.
  - Creating a file in an intermediate folder splits the row.
  - New File on a joined row creates the file in the deepest folder.

Review gate: in the real app, open a Java-style tree and check the joined rows,
reveal, rename, delete, drag and drop, and toggling the setting. Use `Try:`
commands in `post-init.js`.

**Implementation context:**
- Files in `extensions/@knot/explorer/src`:
  - `rows.ts`: `entryItem` and `idPath`.
  - `tree.ts`: `getChildren`.
  - `reveal.ts` and `actions.ts`: the callers of `idPath`.
  - `watch.ts`: `refreshChanged`.
  - `state.ts`: a map, per window and next to `loaded`, from each chain folder's
    URI to the parent row IDs that built the chain.
  - `settings.ts`, and `extension.ts`, which observes the setting.
- Mirror `explorer.showIgnored`: its definition, the observer that calls
  `refreshAll`, and the filtering in `getChildren`.
- Tests: `extensions/@knot/explorer/test/explorer.test.ts`, and
  `crates/knot-ext-workbench/tests/workbench/explorer.rs`.

### 3. Changes view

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

## Finishing

Remove this plan and the roadmap item once all checkpoints land. The design
notes will already be in the docs updated above.
