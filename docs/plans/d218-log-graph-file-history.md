# D218 — Log, graph, and file history

Status: 🚧 in progress. Source: [roadmap D218](../roadmap.md),
and D303 as checkpoints 5 to 7.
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
- **Git's default commit order**, newest first: a page walks only its own
  commits, while `--topo-order` and `--date-order` walk the whole history when
  the repository has no commit-graph file. Equal or wrong commit dates can
  list a parent before its child, which the lane layout must tolerate.
- **Git's cursor** holds the commits still to walk from: the starting tips and
  the parents of listed commits that are not listed yet. A deep page costs as
  much as the first, and commits made while paging never shift later pages.
  When a parent came before its child, a later page can repeat commits, which
  `@knot/vcs` drops. A filtered log gives no usable parents, so its cursor is
  the pinned tips and a count to skip. A file's log is read from its start for
  each page, since `--skip` misses the renames `--follow` needs.
- **No graph in filtered lists.** Text, author, and file filters leave gaps
  between commits, and `git log --follow` gives no usable parents. A branch
  filter keeps the graph.
- **Diffs compare with the first parent**, merges included; a root commit
  compares with empty text. Both sides are read-only snapshots. A click
  previews and keeps focus in the list; double-click or Enter keeps the tab.
- **Refresh** only when `refs` answers something new, since `changed` also
  fires on every index write.
- **A hidden log runs no Git**: no `refs` or `log` call before the log is first
  shown or while it is hidden, and one refresh, if a change was reported
  meanwhile, when it is shown again. `ViewRegistration.onDidChangeShown` tells
  it, reporting only to the tool window's owner.

## Exclusions

- Checkout, cherry-pick, revert, and reset from the log: roadmap D305.
- One scrollable diff of a whole commit (D232) and blaming older revisions
  (D288).
- Comparing two arbitrary commits, and searching changed text (`git log -S`).

## Checkpoints

### 1. ✅ Tree rows: graph, cells, and pills

Tree items take a `graph`, `cells` in the view's `columns`, and `pills`; see
[extension trees](../architecture/semantic-ui.md#extension-trees) and the
[UI guide](../extension-api/ui.md#groups-status-and-actions). The graph shows
16 lanes, and `graph.color0` to `graph.color7` color it.

### 2. ✅ Tree paging and long lists

A provider answers `getChildren` with a `TreePage`, from `context.after` or with
at least `context.count` rows; see
[extension trees](../architecture/semantic-ui.md#extension-trees) and the
[UI guide](../extension-api/ui.md#load-a-long-tree-in-pages). In the test host,
`treePage` asks for one page. The [`tree` bench](../reports/benchmarks.md#extension-trees-tree)
draws 50,000 loaded rows.

### 3. ✅ Tree selection event

`ViewRegistration.onDidChangeSelection` reports the selected row of each
instance, and null while a refresh leaves that row out; see
[extension trees](../architecture/semantic-ui.md#extension-trees) and the
[UI guide](../extension-api/ui.md#activation-selection-and-editing-in-trees).
The selection at the time of the call is not reported. In the test host,
`selectTreeItem` selects a row and runs the listeners.

### 4. ✅ Resizable members in rows

A `pixels` member of a row with a `resize` name has a handle on its left edge;
see the [UI guide](../extension-api/ui.md).

### 5. ✅ Disposables end with their holder

The host disposes an `s.disposable` when the last lifecycle holding it ends;
see [the extension host](../architecture/extension-host.md). That quit does not
wait for these calls has no test: quitting makes none.

### 6. ✅ Callbacks know their caller's window

An `s.callback` function receives `{ window, signal }` after its argument, as a
contract method does; see
[the extension host](../architecture/extension-host.md). A TypeScript sender
that uses it annotates the parameter as `ContractCallContext`.

### 7. ✅ Backends register with callbacks (D303)

A backend passes `vcs.register` its ID and functions and holds a disposable; see
[version control](../architecture/version-control.md#repositories) and
[packages](../extension-api/packages.md#contracts-knot-defines). Diff tabs stay
open when their backend stops. New backend methods also go in the defaults of
`extensions/@knot/vcs/test/backend.ts`, in `fake.js`, and in `contracts.rs`;
`probe::ask` in `crates/knot-ext-vcs/tests/vcs` asks the Git backend one.

### 8. ✅ Backend: refs and log

The Git backend answers `refs` and `log`; see
[log and refs](../architecture/version-control.md#log-and-refs) and
[Git](../architecture/version-control.md#git). `fake.js` answers both with
nothing yet.

Measured at 200 commits a page over all refs; Linux was not, for lack of a full
clone:

- Go (62,000 commits, 472 tips): about 20 ms and 28 MB for page 1 and for page
  100. Page 100 with `--skip` took 159 ms, and page 1 with `--topo-order`
  482 ms and 132 MB.
- V8 (92,000 commits, 30,902 tips): about 250 ms and 107 MB for page 1, and
  192 ms for page 100, plus 458 ms to list the refs.

### 9. ✅ The Log tool window

`vcs.log` lists a repository's commits with their graph and refs; see
[log and refs](../architecture/version-control.md#log-and-refs). `log.ts` holds
each window's state and `lanes.ts` the lane layout. In the product tests,
`history` in `crates/knot-ext-vcs/tests/vcs/log_view.rs` scripts the fake
backend's commits, and `asked` lists the `refs` and `log` calls it received.
The palette matches a query against one keyword at a time, so a phrase to find
a command by, such as "git log", is a keyword of its own.

### 10. 🚧 Commit details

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
- `log.ts` from checkpoint 9, with a second embedded tree and an extension
  buffer; `childrenOf` in `rows.ts` for file rows; `output.ts` for the
  settings of a read-only editor in a tool window.
- Uses checkpoints 3 and 4.

**Model:** Sonnet.

### 11. Polished commit details

Deliverables:
- `decoration` on a tree item: `{ color, badge, tooltip }`, as a resource
  decoration has, painted by the same native code in place of the one of the
  row's `resource`.
- The log's file rows look identical to those of the Changes view: one function
  in `status.ts` makes a status's decoration for both, and one in `rows.ts`
  makes the rows. The log's pills go, and its rows carry their `resource`.
- The message in interface text instead of an editor, under the files:
  - the subject in bold;
  - one muted line with the author, date, short hash, and a button that copies
    the full hash;
  - the body, selectable, with hard-wrapped lines joined. Blank lines, lists,
    indented lines, and trailers keep their breaks.
- The split between files and message stays where the user dragged it, whatever
  the commit. A long message scrolls, from its top for each commit.

Validation:
- Tree tests: an item's `decoration` painted, and winning over its resource's.
- Product tests: a commit's row and a Changes row of the same status have the
  same decoration, and a file changed in the working tree shows what the commit
  did to it.
- Package tests: joining lines, a commit without a body, a failure to load.

Review gate: `just check`, then compare the files with the Changes view, and hold
Down through commits with short and long messages.

**Implementation context:**
- `row_decoration` in `src/app/tree_view.rs`; `TreeItem` in
  `crates/knot-protocol/src/lib.rs`, `bootstrap.ts`, and `knot.d.ts`.
- `render` and `showDetails` in `log.ts`; `decorate` in `status.ts`.
- `controls` members with `selectable` labels, in a column sized in `pixels`
  with a `resize` name. A column whose members all keep their size scrolls; a
  key per commit starts it at the top.

**Model:** Sonnet.

### 12. Diffs of a commit's files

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

### 13. Filters and file history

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
