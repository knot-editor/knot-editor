# D292 — Native workspace file tree

Status: 🚧 approved, not started. Roadmap item [D292](../roadmap.md).

## Goal

The explorer shows every change on disk, in projects of any size, without
pushing listings or watch batches through JavaScript. Native code builds the
file rows from the workspace file index and keeps them current; the explorer
package builds the UI around them: commands, menus, toolbar, and settings.

## Design

- **Core owns the slow work and the component; JavaScript builds the UI.**
- **A `files` content kind** for `workbench.registerView`, beside `tree`. It
  is a source for the existing `TreeView`, so expansion, selection, speed
  search, drag, and inline editing stay shared. Any package may register one.
- **Native rows.** The window's workspace roots are the top rows; folder
  contents are listed from the [file index](../architecture/documents-and-persistence.md#workspace-file-index),
  or from disk for a root the index cannot watch (no live updates, as today).
  Native code sorts (folders first, then name), drops ignored entries unless
  shown, follows compact-folder chains, and sets each row's `resource`, icon,
  and decorations. A row's ID is derived from its root and URI, so a folder
  under two overlapping roots has two rows.
- **Options, not callbacks.** The registration carries `compactFolders`,
  `showIgnored`, and an `empty` item (the "Open Folder" row); the view
  registration's `setOptions` changes them. The package maps its settings onto
  them.
- **Change feed.** After the index applies a batch or scan, it reports the
  directories whose entries changed, or that everything may have, to
  subscribers. A files view reloads only the loaded folders named, plus the
  rows above a chain that the change splits or extends.
- **Reveal by resource.** `revealResource(uri, window)` computes the row path
  natively (chains included). Auto-reveal stays in the package: it calls
  `revealResource` when the active tab changes.
- **Commands target a resource.** The command context gains
  `ctx.resource` (URI and kind): the clicked tab or row, else the focused
  tree's selected row, else the focused editor's document. It generalizes
  today's `FileArgument` of the native `file.*` commands, so native and
  JavaScript commands act on a file without knowing where they were invoked.
- **One `resource` menu.** A new `resource` menu location is appended to the
  menu of every surface that shows a resource: document tabs and the rows of
  any tree. Conditions gain a `resource:<kind>` subject (`resource:file`,
  `resource:folder`, `resource:root`, and their `!` forms), evaluated
  natively, so no JavaScript runs before a menu opens; a command whose
  condition is false is left out. Copy Path, Reveal, and Open in Terminal are
  added once instead of by the chrome, explorer, and VCS packages each;
  explorer-only items add `view:builtin.explorer`.
- **Per-row `actions` stay** for what belongs to one tree, such as the VCS
  staging buttons and Show Diff.
- **Compact folders are global only**: the per-row split and join of a chain
  go, as neither VS Code nor IntelliJ has them.

## Exclusions

- Selecting several rows.
- Moving tree-specific row actions to the `resource` menu.
- Native file operations: new, rename, delete, clipboard, drop, and Open in
  Terminal stay package commands over the public file API.
- Hover buttons on files rows.
- Changes to `files.watch`; Git and project settings keep using it.

## Checkpoints

### 1. Index change feed

Deliverables: `FileIndex` subscribers receive, in order, after each applied
batch or scan, the directories whose stored entries changed, or a whole-root
change. The application file index exposes a subscription per root lease.

Validation: model tests: an added, removed, or reclassified entry names its
directory; a new directory's contents are covered by naming the directory; a
rescan reports the whole root; an unchanged relisting reports nothing;
subscribers see batches in apply order.

Review gate: review the feed API; `just check`.

**Implementation context:** `crates/knot-model/src/files/index.rs`: collect
changed directory paths in `refresh` and `scan_again`, report from `apply`
and `scan` while the `updating` lock is held, so order follows application.
Subscribers are plain callbacks kept in `State`, mirroring the watch
registry's subscription guard in `crates/knot-model/src/watch.rs`. Expose it
through `src/app/file_index.rs` (`ApplicationFileIndex`).

**Model:** Sonnet.

### 2. `files` content kind: roots and listings

Deliverables: `content: { kind: "files", showIgnored?, empty? }` and
`setOptions`; native root rows per window, replaced on workspace changes;
folder listings from the index, or disk; sorting; ignored filtering; the
empty item with no roots.

Validation: product tests on a memory provider: roots and listings appear in
order; `showIgnored` toggles ignored rows; a workspace change replaces the
roots; the empty item shows with no roots.

Review gate: register a files view from post-init.js in the running app and
browse a project; `just check`.

**Implementation context:** add the source beside the provider path in
`src/app/tree_view.rs`, likely as `tree_view/files.rs`: children come from a
native lister instead of `TreeProviderIdentity`, keeping `ChildrenState`,
expansion, and selection. Registration goes through
`src/app/extensions/semantics.rs` (mirror `register_tree_provider`), the
protocol in `crates/knot-protocol`, and the JS types in
`crates/knot-host/src/js/{knot.d.ts,bootstrap.ts}`. Listing reuses
`FileIndex::list` as `indexed_uri` in `src/app/extensions/host/handlers.rs`
does. Icons and decorations resolve as they do for rows with a `resource`.

**Model:** Opus — a new core component in the tree view.

### 3. Live refresh and reveal

Deliverables: files views subscribe to the change feed of their roots and
reload only loaded folders it names, or all on a whole-root change;
`revealResource`.

Validation: product tests: creating, deleting, and renaming entries on disk
updates the loaded folders and leaves collapsed ones unloaded; a nested
folder created during a rescan appears; a rescan reloads all loaded folders;
`revealResource` expands and selects a deep file; a closed window drops its
subscription.

Review gate: in the post-init.js view, create a nested folder from a
terminal and see it appear; `just check`.

**Implementation context:** subscriptions follow the window's root leases in
`src/app/file_index.rs`; reloads reuse `TreeView::invalidate`, and
`revealResource` builds the path for `TreeView::reveal`. The bridge mirrors
`reveal_tree_item` in `src/app/extensions/semantics.rs`.

**Model:** Opus — lifecycle and async ordering between the index and views.

### 4. Compact folders

Deliverables: the `compactFolders` option; native chain following on
listing; refresh of the rows above a chain that a change splits or extends;
`revealResource` through chains.

Validation: product tests: a single-child chain shows as one row; adding a
sibling splits it; removing one joins it; reveal finds a file below a chain;
toggling the option reloads.

Review gate: toggle compact folders in the post-init.js view and create and
delete folders inside a chain; `just check`.

**Implementation context:** port the rules of
`extensions/@knot/explorer/src/chains.ts` and
`extensions/lib/tree/src/compact.ts` into the files source.

**Model:** Sonnet.

### 5. Resource command target

Deliverables: `ctx.resource` on the command context, resolved from the
clicked tab or row, else the focused tree's selection or editor's document;
the `resource:<kind>` condition subject over it; the native `file.*` commands
read it instead of `FileArgument`'s own resolution; `selectedTreeItem`
callers that only want the resource move to it.

Validation: model tests for the condition subject; product tests: `file.*`
commands and a JS command see the same resource from a tab, an explorer row,
a VCS row, and a focused editor; `resource:` conditions gate key bindings on
a tree row.

Review gate: review the target API; `just check`.

**Implementation context:** `crates/knot-model/src/commands/condition.rs`
(a `Subject::Resource` beside `View` and `Language`, filled into
`ContextScope`); target capture and scope in
`src/app/product/key_routing.rs` (`target_view_scope`) and
`src/app/product/surface_menu.rs` (`capture_tab_target`); the resolution in
`on_file` and `FileArgument` in `src/app/product/commands.rs`;
`selected_tree_resource` on the extension view; the command context type in
`crates/knot-host/src/js/knot.d.ts`.

**Model:** Opus — crosses command targets and admission.

### 6. `resource` menu location

Deliverables: the `resource` location, shown after a tab's or a tree row's
own items when the surface has a resource, filtered by its conditions; the
row menu opens for a row with a resource even without row actions; the
chrome package adds the `file.*` items and Open in Terminal there once, and
the tab menu entries and VCS `native(uri)` row actions it replaces go.

Validation: model tests for the location; product tests: a file tab, an
explorer row, and a VCS row show the same file items; a folder row shows
folder items only; Shift+F10 opens the same menu.

Review gate: right-click a tab, an explorer row, and a VCS row in the running
app; `just check`.

**Implementation context:** `crates/knot-model/src/menus.rs`
(`MenuLocation`), the tab menu path in `src/app/product/surface_menu.rs`
(`menu_groups`, `open_tab_menu`), the row context menu in
`src/app/tree_view.rs`, `extensions/@knot/chrome/src/menus.ts`, and
`extensions/@knot/vcs/src/rows.ts` (`native`).

**Model:** Sonnet.

### 7. Explorer on the `files` kind

Deliverables: the explorer registers a `files` view; its row actions become
`resource` items over conditioned commands; commands, drop, inline editing,
and clipboard read `ctx.resource` and row resources;
auto-reveal calls `revealResource`; settings map onto `setOptions`.
`watch.ts`, `chains.ts`, and the row building in `rows.ts` and `tree.ts` are
removed, with `lib/tree/src/compact.ts` if nothing else uses it.

Validation: the explorer's package tests rewritten for the new surface;
product tests for the explorer's commands on native rows.

Review gate: in the running app, use every explorer command, drag and drop,
auto-reveal, compact folders, and show ignored, and let an agent create
folders while it runs; `just check`.

**Implementation context:** `extensions/@knot/explorer/src/*` and its tests;
`@knot/vcs/src/rows.ts` still imports `lib/tree/src`. Update
[semantic UI](../architecture/semantic-ui.md#extension-trees) and the
explorer's description there.

**Model:** Sonnet.
