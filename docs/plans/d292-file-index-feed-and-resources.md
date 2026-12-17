# D292 — Explorer on the file index, and resource commands

Status: 🚧 approved, not started. Roadmap item [D292](../roadmap.md).

## Goal

The explorer shows every change on disk, because it refreshes from the
[file index](../architecture/documents-and-persistence.md#workspace-file-index)
it lists from, not from a watch of its own. Commands and menus act on a
resource wherever it was invoked: a tab, a tree row, or an editor.

## Design

- **The index is the single source of truth.** Today the explorer watches
  each root with `files.watch` and relists through the index, so a batch can
  arrive before the index applied the same change and the reload shows the
  old listing. The index instead passes on each watch batch, unchanged,
  after it applied it, and the explorer refreshes from that.
- **A public feed.** `files.onIndexChanged(root, listener)` delivers the
  index's watch batches, the same URIs `files.watch` would report, including
  those inside ignored directories, and the root itself after a rescan. No
  diffing: a batch may name an unchanged entry, such as a file whose content
  changed. **The same change may arrive twice**: a change Knot makes itself
  is delivered when Knot applies it, and again when the watch reports it.
  A batch means "re-read these", never one event per change; the public
  guide must say so. Ignored directories, which the index never scans, list from disk,
  so the explorer reflects the file system everywhere. A root the index
  cannot watch has no feed and is browsed without live updates, as today.
- **The explorer's rows, chains, and per-folder compacting stay in
  TypeScript.** Only `syncWatches` moves from `files.watch` to the feed.
- **Commands target a resource.** The command context gains `ctx.resource`
  (URI and kind): the clicked tab or row, else the focused tree's selected
  row, else the focused editor's document. It generalizes today's
  `FileArgument` of the native `file.*` commands, so native and JavaScript
  commands act on a file without knowing where they were invoked.
- **One `resource` menu.** A new `resource` menu location is appended to the
  menu of every surface that shows a resource: document tabs and the rows of
  any tree. Conditions gain a `resource:<kind>` subject (`resource:file`,
  `resource:folder`, `resource:root`, and their `!` forms), evaluated
  natively, so no JavaScript runs before a menu opens. Copy Path, Reveal, and
  Open in Terminal are added once instead of by the chrome, explorer, and VCS
  packages each; explorer-only items add `view:builtin.explorer`.
- **Per-row `actions` stay** for what belongs to one tree, such as the VCS
  staging buttons and Show Diff.

## Exclusions

- A native file tree: rows, sorting, filtering, chains, and reveal stay in
  the explorer package.
- Selecting several rows.
- Changes to `files.watch`; Git and project settings keep using it.

## Checkpoints

### 1. Index change feed 🚧

Deliverables: `FileIndex` subscribers receive each watch batch, unchanged,
after the index applied it, in order, and the root after a rescan. The
application file index exposes a subscription per root lease.

Validation: model tests: a subscriber receives a batch only after a listing
reflects it; a change inside an ignored directory is delivered; a rescan
delivers the root; subscribers see batches in apply order.

Review gate: review the feed API; `just check`.

**Implementation context:** `crates/knot-model/src/files/index.rs`: deliver
from `apply` and `scan` while the `updating` lock is held, so order follows
application. Check that the index's root watch reports changes inside
ignored directories, and ask for them if not.
Subscribers are plain callbacks kept in `State`, mirroring the watch
registry's subscription guard in `crates/knot-model/src/watch.rs`. Expose it
through `src/app/file_index.rs` (`ApplicationFileIndex`).

**Model:** Sonnet.

### 2. `files.onIndexChanged` and the explorer on it

Deliverables: the public `files.onIndexChanged`, disposed with its lifecycle;
the explorer's `syncWatches` subscribes to it instead of `files.watch`.

Validation: product tests: a file created on disk is listed by `files.list`
when its batch arrives, including inside an ignored directory; a closed lifecycle drops its subscription; a root the
index cannot watch rejects as `files.watch` does. Explorer package tests:
batches reload the loaded folders they name and the rows above a changed
chain.

Review gate: in the running app, create nested folders and files from a
terminal and see them appear in the explorer; `just check`.

**Implementation context:** the handler beside `WatchFilesArguments` in
`src/app/extensions/host/handlers.rs`, using `indexed_uri` to find the index;
the protocol in `crates/knot-protocol`; the JS types and bootstrap in
`crates/knot-host/src/js/{knot.d.ts,bootstrap.ts}`; the guide in
`docs/extension-api/application.md`; `extensions/@knot/explorer/src/watch.ts`.

**Model:** Sonnet.

### 3. Resource command target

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

### 4. `resource` menu location

Deliverables: the `resource` location, shown after a tab's or a tree row's
own items when the surface has a resource, filtered by its conditions; the
row menu opens for a row with a resource even without row actions; the
chrome package adds the `file.*` items and Open in Terminal there once, and
the tab menu entries, explorer row actions, and VCS `native(uri)` row actions
it replaces go; explorer commands read `ctx.resource`.

Validation: model tests for the location; product tests: a file tab, an
explorer row, and a VCS row show the same file items; a folder row shows
folder items only; Shift+F10 opens the same menu.

Review gate: right-click a tab, an explorer row, and a VCS row in the running
app; `just check`.

**Implementation context:** `crates/knot-model/src/menus.rs`
(`MenuLocation`), the tab menu path in `src/app/product/surface_menu.rs`
(`menu_groups`, `open_tab_menu`), the row context menu in
`src/app/tree_view.rs`, `extensions/@knot/chrome/src/menus.ts`,
`extensions/@knot/explorer/src/{actions,menus,commands}.ts`, and
`extensions/@knot/vcs/src/rows.ts` (`native`). Update
[semantic UI](../architecture/semantic-ui.md#extension-trees) and the
[commands](../architecture/commands.md) reference.

**Model:** Sonnet.
