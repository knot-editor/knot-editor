# D218 — Log, graph, and file history

Status: 🚧 approved, not started. Source: [roadmap D218](../roadmap.md),
and D303 as checkpoints 5 and 6.
Builds on [version control](../architecture/version-control.md) and
[extension trees](../architecture/semantic-ui.md#extension-trees).

## Outcome

A Log tool window at the bottom lists a repository's commits with the branch
graph. Beside it, a pane follows the selected commit with its message and
changed files, and a file opens its diff in the center. The same log can be
filtered by text or author, or show one file's history across renames.

## Design

- **One log per window**, `vcs.log`, a layout tool window owned by `@knot/vcs`:
  controls over the commit tree at the left, details at the right. File
  history is a filter of this log, not a second view.
- **The native tree is extended**, generally rather than for the log:
  - `graph`: the row's dot (lane, color) and the lines of its upper and lower
    half, each from lane to lane with a color key. Painted natively, with no
    gaps between rows. Lanes past a cap are clipped.
  - `cells`: trailing texts aligned in the columns the view declares, for
    author and date. They give way before the label in a narrow window.
  - `pills` replaces `pill`, so a commit can show several refs.
- **Paging.** `getChildren` may return `{ items, more }`. Near the end of the
  loaded rows the tree asks for more, with the last row's ID as `after`. An
  invalidation asks again for as many rows as are loaded, so a refresh keeps
  the scroll position and selection.
- **Selection.** `onDidChangeSelection` on a view registration reports the
  window, the instance, and the row ID or null. It is coalesced: a slow
  listener gets only the latest selection.
- **A backend registers its handlers** (D303): `vcs.register` takes the
  backend's ID and its methods as callbacks, and returns a disposable. One
  contract replaces `backendContract(id)` and its factory. The host disposes
  what a stopped package still held, so its backend goes away at once.
- **The backend answers questions; `@knot/vcs` lays out lanes** in a pure
  function that carries its state from page to page. New backend methods:
  - `refs(repository)`: branches, remote branches, tags, and HEAD, each with
    its commit.
  - `log({ repository, ref?, file?, message?, author?, cursor?, count })`:
    commits with their parents, and an opaque cursor or null.
  - `commitDetails({ repository, commit })`: the full message, the first
    parent, and the changed files with status and old path.
  - `textAt({ repository, commit, file })`: a file's text, or null when absent
    or binary.
- **Git's cursor** pins the tips the first page started from and a count to
  skip, so commits made while paging never shift later pages.
- **No graph in filtered lists.** Text, author, and file filters leave gaps
  between commits, and `git log --follow` gives no usable parents. A branch
  filter keeps the graph.
- **Diffs compare with the first parent**, merges included; a root commit
  compares with empty text. Both sides are read-only snapshots. A click
  previews and keeps focus in the list; double-click or Enter keeps the tab.
- **Refresh** only when `refs` answers something new, since `changed` also
  fires on every index write.

## Exclusions

- Checkout, cherry-pick, revert, and reset from the log: roadmap D305.
- One scrollable diff of a whole commit (D232) and blaming older revisions
  (D288).
- Comparing two arbitrary commits, and searching changed text (`git log -S`).

## Checkpoints

### 1. Tree rows: graph, cells, and pills

Deliverables:
- `graph`, `cells` with the view's `columns`, and `pills` on tree items, with
  existing `pill` users moved over.
- Graph color keys with native defaults for dark and light themes.

Validation:
- Marshalling tests, including invalid lanes and too many cells.
- Tree tests: column alignment, narrow widths, several pills, selected rows.

Review gate: `just check`, then a Try: command showing a sample tree with a
branch, a merge, and a crossing, at two zoom levels.

**Implementation context:**
- `TreeItem` in `crates/knot-protocol/src/lib.rs`; marshalling in
  `crates/knot-host/src/engine/marshal.rs`; `treeItem` in
  `crates/knot-host/src/js/bootstrap.ts`; `knot.d.ts`.
- Rendering: `pill_element` and `render` in `src/app/tree_view.rs`,
  `src/app/tree_view/style.rs`, sizes in `src/app/design_system.rs`.
- View options: `TreeArguments` in `src/app/extensions/semantics.rs`, passed
  as `density` is.
- `pill` users: `@knot/bookmarks` (`rows.ts`), `@knot/projects`
  (`welcomeSection.ts`), `@knot/welcome` (`contract.ts`, `sections.ts`,
  `providers.ts`).

**Model:** Sonnet.

### 2. Tree paging and long lists

Deliverables:
- Paged `getChildren` as above, for the root and for any parent.
- Rows are flattened again only when they change, and rendering no longer
  clones or remeasures every row.

Validation:
- Tree tests: one request at a time; a page arriving after an invalidation is
  dropped; a failed page offers a retry; a refresh keeps scroll and selection;
  End, speed search, and `reveal` over the loaded rows.
- A bench of rendering with 50,000 loaded rows, before and after.

Review gate: `just check`, the bench numbers, then scrolling a Try: tree of
50,000 rows.

**Implementation context:**
- `ChildrenState`, `apply_response`, `sync_list`, `visible_rows`, and `render`
  in `src/app/tree_view.rs`. A row's height may change with its content, so
  `sync_list` must still remeasure rows whose item changed.
- `TreeChildrenRequest` and `TreeChildrenResponse` in `knot-protocol`;
  `handle_tree_event` in `src/app/extensions/host.rs`; the `getChildren` call
  in `bootstrap.ts`; `treeItems` in `scripts/extensions/testing/host.ts`.
- Tests in `src/app/tree_view/tests.rs` and
  `src/app/extensions/host/engine_tests.rs`.

**Model:** Opus. Generations, paging, and scroll stability interact.

### 3. Tree selection event

Deliverables:
- `ViewRegistration.onDidChangeSelection`, for tool-window and embedded trees.

Validation:
- Product tests: keyboard, click, speed search, and `reveal`; the selected row
  disappearing; coalescing under a slow listener; two windows; no event after
  disposal or unload.

Review gate: `just check`.

**Implementation context:**
- `selected` is written in about a dozen places in `src/app/tree_view.rs`;
  route them through one setter that emits a `TreeViewEvent`.
- Mirror fold notifications: `editor_folds_observed` and
  `acknowledge_editor_folds` in `src/app/extensions/host.rs`, `dispatchFolds`
  in `bootstrap.ts`. Release with the view registration.
- Test host: `setSelectedTreeItem` in `scripts/extensions/testing/host.ts`.

**Model:** Opus. A new notification with ownership across lifecycles.

### 4. Resizable members in rows

Deliverables:
- `resize` works on a `pixels` member of a row, with a handle on its left
  edge, remembered by name as in columns. Rows allow a larger maximum than
  the 480 pixels of columns.

Validation:
- Layout tests: dragging, limits, zoom, and a remembered width.

Review gate: `just check`, then dragging the divider of a Try: layout.

**Implementation context:**
- `resize_handle` and the drag in `src/app/view_layout.rs`, now guarded by
  `!row`; `src/app/layout_sizes.rs`; the `resize` text in `knot.d.ts` and
  `docs/extension-api/ui.md`.

**Model:** Sonnet.

### 5. Disposables end with their holder

Deliverables:
- When a package stops, the host calls each `s.disposable` it received through
  a contract and had not disposed. Today the provider is told nothing.

Validation:
- Product tests: unload, restart, and a failed activation of the holder; a
  disposable already disposed is not called again; a provider that stopped
  first; application quit does not wait for these calls.
- `@knot/tasks` drops the tasks of a package that stopped.

Review gate: `just check`.

**Implementation context:**
- `crates/knot-model/src/providers.rs` (`grant`, `remove_lifecycle`) knows
  which lifecycle holds which handle; it must also know which handles are
  disposables (`disposable` in `crates/knot-host/src/js/contract.ts`).
- Teardown: `remove_lifecycle` in `src/app/extensions/semantics.rs` and
  `remove_foreground_lifecycle` in `src/app/extensions/host.rs`. The calls
  belong to the provider's lifecycle, since the holder's is gone.
- Tests: `src/app/product/tests/contracts.rs`.

**Model:** Opus. Teardown ordering across two lifecycles.

### 6. Backends register with callbacks (D303)

Deliverables:
- `vcs.register({ id, ...methods })` returning a disposable, with every
  current backend method as an `s.callback`. `backendContract`, its memoizing,
  and `unregister` are gone.
- `@knot/vcs` drops a backend, with its marks and rows, when its registration
  is disposed. No other user-visible change.
- `packages.md`, the architecture, and the decision on backends updated, and
  D303 removed from the roadmap.

Validation:
- The existing `@knot/vcs` and `@knot/git` suites, moved to the new form.
- Two backends at once, the same ID registered twice, and a backend restarted.

Review gate: `just check`, then restart `@knot/git` in Knot: the gutter and
the Changes view clear and come back.

**Implementation context:**
- `extensions/@knot/vcs/src/contract.ts`; mirror `define` in
  `extensions/@knot/tasks/src/contract.ts` for callbacks and a disposable.
- Callers to move to the registered methods: `extension.ts` (also
  `registered`, `drop`, and `backends`), `repositories.ts`, `filediff.ts`,
  `commit.ts`. A call racing a stop still rejects `ContractNotFound`, so
  `isGone` stays.
- Backends: `extensions/@knot/git/src/main.ts` and `vcs.d.ts`;
  `crates/knot-ext-vcs/tests/vcs/fake.js`.
- Tests binding `backendContract`: `contracts.rs`, `status.rs`, `blame.rs`,
  and `ref.rs` in `crates/knot-ext-vcs/tests/vcs`, and most of
  `extensions/@knot/vcs/test`.

**Model:** Sonnet.

### 7. Backend: refs and log

Deliverables:
- `refs` and `log` among the backend's methods, served by `@knot/git`, including
  every filter and `--follow`.

Validation:
- Parser unit tests.
- Tests on temporary repositories: merges, several tips, tags, a detached and
  an unborn HEAD, paging while a commit lands, each filter, and a rename
  followed.

Review gate: `just check`, and the time of the first page and of a deep page
on a large repository such as Linux. If they are slow, revisit commit order
before continuing.

**Implementation context:**
- `extensions/@knot/vcs/src/contract.ts`, and its restatement in
  `extensions/@knot/git/src/vcs.d.ts`.
- New `extensions/@knot/git/src/log.ts`, mirroring `blame.ts` (a pure parser
  and a `git()` call), registered in `main.ts`. Calls pass
  `--literal-pathspecs` already.
- Fake backend in `crates/knot-ext-vcs/tests/vcs/fake.js`; Git tests beside
  `tests/vcs/blame.rs`, over `repo.rs`.

**Model:** Sonnet.

### 8. The Log tool window

Deliverables:
- `vcs.log` at the bottom left, hidden at first, with its icon and a Show Log
  command: the graph, ref pills, author and date, loading more on scroll.
- A branch dropdown ("All branches" first), and a repository dropdown when the
  window has several.
- Refresh when refs change; Copy Commit Hash in the row menu.

Validation:
- Unit tests of the lane layout: linear, branch and merge, octopus, several
  roots, lane reuse, and the same result whatever the page size.
- Product tests over the fake backend: paging, both dropdowns, and a refresh
  that keeps the selection.

Review gate: `just check`, then browse Knot's log and one of a repository with
many merges, committing from a terminal meanwhile.

**Implementation context:**
- New `log.ts` and a pure `lanes.ts` in `extensions/@knot/vcs/src`. Mirror
  `commit.ts` for a per-window layout holding an embedded tree and a
  repository dropdown, and `rows.ts` for row IDs.
- Wire into `extension.ts` where `changed` is handled and repositories are
  found again. Reuse `relativeDate` from `blame.ts`.

**Model:** Opus. The lane layout is a subtle incremental algorithm.

### 9. Commit details

Deliverables:
- `commitDetails` in the backend's methods and in `@knot/git`.
- A resizable pane beside the log with the changed files over the hash,
  author, date, and full message in a read-only editor. It follows the
  selection after a short rest, and a late answer never replaces a newer one.

Validation:
- Git tests: a merge, a root commit, a rename, a deletion.
- Product tests: following the selection, a stale answer dropped, and the pane
  emptied with no selection.

Review gate: `just check`, then hold Down through the log.

**Implementation context:**
- `log.ts` from checkpoint 8, with a second embedded tree and an extension
  buffer; `childrenOf` in `rows.ts` for file rows; `output.ts` for the
  settings of a read-only editor in a tool window.
- Uses checkpoints 3 and 4.

**Model:** Sonnet.

### 10. Diffs of a commit's files

Deliverables:
- `textAt` in the backend's methods and in `@knot/git`.
- `languages.forFile(uri)`, the language Knot would give a file by its name,
  so snapshots of files no longer on disk are highlighted.
- A file row opens its diff, titled with the file and short hash. Each commit
  and file has at most one tab. A binary file shows a message instead.

Validation:
- Product tests: added, modified, deleted, renamed, and binary files; preview
  and kept tabs; the same file from two commits.
- API tests of `languages.forFile`.

Review gate: `just check`, then step through a commit's files with the
keyboard.

**Implementation context:**
- New `commitdiff.ts` in `extensions/@knot/vcs/src`, through the `diff`
  contract. `filediff.ts` shows the open, reuse, and preview handling, but
  follows a working document, so don't extend it.
- `git cat-file --filters <commit>:<path>` as in
  `extensions/@knot/git/src/baseline.ts`.
- Language detection: `src/app/languages.rs` and
  `crates/knot-model/src/languages.rs`; the `languages` API in `bootstrap.ts`
  and `knot.d.ts`.

**Model:** Sonnet.

### 11. Filters and file history

Deliverables:
- A Filter button that asks for text matching the message, or an author with
  `author:name`. The active filter shows above the list with a clear button.
- Show File History, from the palette, the editor menu, and the `resource`
  menu on files: the log filtered to that file, across renames. A commit's
  diff then opens for the file under its name at that commit.
- Durable behavior and rationale moved into the docs; the plan and the roadmap
  item removed.

Validation:
- Product tests: each filter set and cleared, no graph while filtered, no
  matches, file history across a rename, and a file outside any repository.

Review gate: `just check`, then file history of a renamed file from the
explorer and from an editor.

**Implementation context:**
- `log.ts`; the native text input of `workbench` for the filter; `menus.add`
  as in `extension.ts` (`content`) and `extensions/@knot/explorer/src/menus.ts`
  (`resource`); the repository of a file through `find` in `repositories.ts`.
- Docs: `docs/architecture/version-control.md`,
  `docs/architecture/semantic-ui.md`, `docs/decisions/bundled-packages.md`,
  `docs/decisions/semantic-ui.md` and their index lines, and
  `docs/extension-api/`.

**Model:** Sonnet.
