# D292 — Explorer on the file index, and resource commands

Status: 🚧 in progress. Roadmap item [D292](../roadmap.md).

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

### 1. Index change feed ✅

`FileIndex::subscribe` delivers each applied batch unchanged, in apply order,
and the root after a scan, including changes inside ignored directories; the
application reaches it through `ApplicationFileIndex::covering`. The guard
does not keep the index alive. A change Knot applies itself is delivered
again when the watch reports it.

### 2. `files.onIndexChanged` and the explorer on it ✅

`files.onIndexChanged` ([guide](../extension-api/application.md)) passes on
the index's batches without hidden entries and rejects `ProviderFailure` for
anything but an indexed root; the explorer's `syncWatches` follows it.
`files.watch` still applies its batches to the index, so a root another
package watches can deliver a change a few extra times.

### 3. Resource command target ✅

A captured target carries its resource
([commands](../architecture/commands.md#file-commands)), which JavaScript reads
as `ctx.resource` and `resource:<kind>` conditions test. Tree rows declare
`resource: { uri, kind }`; Knot reports `root` for a workspace root. Product
tests use a generic tree's rows for explorer and VCS rows, and `root` is
covered by a model test only. Per-row menu filtering by `resource:` is part of
checkpoint 4.

### 4. `resource` menu location ✅

The `resource` location ([semantic UI](../architecture/semantic-ui.md#extension-trees),
[commands](../architecture/commands.md)) follows a tab's or tree row's own
items; menu items gain `when`, and the row menu opens for a row with only a
resource. The chrome package adds Reveal, Open in Terminal, and the copy items
once; the explorer adds Reveal in Explorer outside itself. Product tests use a
generic tree for explorer and VCS rows.

### 5. Trees without the `resource` menu 🚧

A tree can leave the `resource` items out of its row menus, for rows that
reference a file rather than stand for it. On VCS changes rows, the shared
Reveal, Open in Terminal, and copy items are noise; their own actions and
Reveal in Explorer are what is wanted there.

Design: `resourceMenu?: boolean` on a tree's `content`, beside `density`,
true by default. With `false`, rows keep their `resource` (for `ctx.resource`,
decorations, and drag) but their menus append no `resource` groups, and a
row without actions opens no menu. The VCS package sets it and adds
`explorer.reveal-active-file` as a row action on its file rows, which acts on
the row's `ctx.resource`; naming the explorer's command is accepted coupling.

Deliverables: the option through the view registration to the tree view; VCS
rows show only their own actions and Reveal in Explorer.

Validation: a product test: a generic tree with `resourceMenu: false` shows
only its row actions, and a row without actions opens no menu; the VCS
package test checks the registration and the Reveal in Explorer action.

Review gate: right-click a VCS changes row and an explorer row in the
running app; `just check`.

**Implementation context:** `ViewContribution` in
`crates/knot-host/src/js/knot.d.ts` and its marshalling in `bootstrap.ts`
and `crates/knot-host/src/engine/marshal.rs`; the view registration in
`knot-protocol`; `open_context_menu` in `src/app/tree_view.rs` and
`row_menu_groups` in `src/app/product/surface_menu.rs`;
`extensions/@knot/vcs/src/{rows,view}.ts` (mirror the explorer's
`REVEAL_ACTIVE` id). Update the extension-trees section of
[semantic UI](../architecture/semantic-ui.md#extension-trees) and the
`registerView` guide.

**Model:** Sonnet.
