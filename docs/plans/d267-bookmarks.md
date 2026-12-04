# D267 — Bookmarks

Source: [roadmap D267](../roadmap.md), which also completes D152 (persistent
Vim global marks).
Related: [semantic UI](../architecture/semantic-ui.md),
[extension API: tool windows and pickers](../extension-api/ui.md),
[storage](../extension-api/application.md#durable-storage),
[contracts](../extension-api/packages.md),
[editor gutter decision](../decisions/editing.md#editor-gutter),
[bundled Vim mode decision](../decisions/bundled-packages.md#bundled-vim-mode).

## Outcome

- Toggle Bookmark marks the caret's line with a dot in the gutter marker lane.
  Toggling it again, or clicking the dot, removes it. Bookmarks follow edits,
  last across restarts, and come back when their file opens again.
- A **Bookmarks tool window** lists bookmarks in three groups: **Current
  file** (the window's active editor), **Other files in workspace** (under the
  window's roots), and **Other bookmarks**. The last two group rows by file,
  and each row shows the line's number and text. Activating a row opens the
  file at that line, a row action removes the bookmark, and each group's
  Remove All clears it.
- A **Bookmarks picker** (Show Bookmarks) lists the same bookmarks in the same
  three sections. It previews the highlighted bookmark and offers Remove as a
  row action.
- Next and Previous Bookmark move the caret between bookmarks in the current
  file, wrapping around.
- Vim's marks `a`–`z` and `A`–`Z` in files are named bookmarks: `ma` sets or
  moves the file's bookmark "a", `mA` the single global bookmark "A", and `'A`
  and `` `A `` jump to it, opening its file when it is closed. They persist,
  show in the gutter, the tool window, and the picker, and Remove deletes them
  like any bookmark.
- `:delmarks` deletes Vim marks, and therefore their bookmarks.
- `:marks` lists Vim's marks in a read-only tab, and Enter on a line jumps to
  that mark.

## Design

### Package and model

A new bundled package, `@knot/bookmarks`, in `knot-ext-workbench`. It uses
public APIs only and needs no native primitive.

- One `storage` record, `bookmarks`, holds `{ schema, bookmarks: [{ uri,
  line, column, text, name? }] }`. `text` is the line's text when last seen,
  so the tool window and picker list closed files without reading them.
  `name` exists only for Vim marks.
- `documents.track` follows open documents. For a document whose URI has
  bookmarks, the package creates a native `Mark` per bookmark, clamping a line
  past the end of a changed file to its last line, plus one contribution set
  with a `dot` gutter mark per bookmark in the `bookmark.marker` color key. The
  dot's command is `bookmarks.remove` with the bookmark's ID, and its hover is
  the name, if it has one.
- A bookmark's position is its `Mark`'s while its document is open. The
  package writes the positions back, along with refreshed `text`, when the
  document saves or closes, debounced after edits, and when it changes a
  bookmark. That keeps a hot-exit-recovered dirty document consistent with its
  bookmarks.
- A deletion that removes a bookmark's text (its `Mark` turns null) drops the
  bookmark. A `Mark` survives a deletion that starts at it, so the package also
  drops a bookmark when one edit replaces its whole line, line break included,
  as deleting a line does.
- A bookmark's identity depends on its name:
  - unnamed: a line bookmark, at most one per line, created at column 0;
  - lowercase `a`–`z`: unique per file and name, as Vim's buffer marks are;
  - uppercase `A`–`Z`: unique across all files, as Vim's global marks are.

  Named bookmarks keep the exact offset Vim set, and setting an existing
  identity moves it.
- Bookmarks follow `documentMoved`: renames and Save As update their URI.

### Categories

The tool window and the picker split bookmarks into three categories, per
window, and hide empty ones:

1. **Current file**: the document of the window's last focused editor
   (`workbench.lastFocusedDocument`), which the tool window follows as Outline
   follows the active editor.
2. **Other files in workspace**: files under one of the window's roots
   (`workspaces.get`).
3. **Other bookmarks**: everything else.

There is no project identity on a bookmark. Project-aware categories wait for
D263, which gives packages a way to tell which project owns a file.

### Commands and keys

The tool window and picker share these commands. Arguments identify a
bookmark by its stable package-assigned ID.

| Command | Default key | Notes |
| --- | --- | --- |
| `bookmarks.toggle` | `cmd-alt-k` | caret line of the focused editor |
| `bookmarks.next`, `bookmarks.previous` | `cmd-alt-l`, `cmd-alt-j` | within the file, wrapping |
| `bookmarks.show` | `cmd-f3` | the picker |
| `bookmarks.remove` | — | `{ id }` |
| `bookmarks.remove-all` | — | `{ category }`, in the command's window |
| `bookmarks.open` | — | `{ id }`: opens the file, caret at the bookmark |

`F3` stays Find Next from the VS Code preset. The toggle and the next and
previous keys are those of VS Code's Bookmarks extension.

### Vim contract

`@knot/bookmarks` serves a `bookmarks` contract over named bookmarks, with
`uri` naming the file of a lowercase mark and ignored for an uppercase one
except by `set`:

- `set({ name, uri, offset })`;
- `get({ name, uri })` returning `{ uri, offset } | null`;
- `remove({ names, uri })`;
- `list()` returning `{ name, uri, offset }[]`, for `:marks`.

`@knot/vim` lists `@knot/bookmarks` in `requires`, drops its `globalMarks`
map, and routes letter marks in file documents through the contract.

- `m{a-zA-Z}` calls `set` with the document's URI. `'` and `` ` `` call `get`,
  and so do operators that take a mark motion (`d'a`). A mark in the current
  document jumps within the buffer. An uppercase mark in another file opens
  its URI through `documents.open` and lands through `jumpToDocument`, which
  is reworked to take a URI.
- In a buffer without a file (untitled or generated), lowercase marks stay in
  Vim's per-buffer map as they do today, so marks and mark motions keep
  working there. Uppercase marks there set nothing, as before.
- Special marks (`'`, `` ` ``, `^`, `<`, `>`, `[`, `]`) stay inside Vim.
- `:delm[arks] {marks}` deletes the listed letter marks, accepting ranges
  such as `a-d` and spaces between names, through `remove` in files and from
  the local map elsewhere. `:delmarks!` deletes all lowercase marks of the
  current buffer. An invalid argument shows Vim's `E475`.
- A `ContractNotFound` makes a letter mark in a file a failing no-op, as an
  unset mark is.

### `:marks`

`:marks` opens a read-only generated tab, as the search results tab is, in
Vim's layout: a `mark line col file/text` header and one row per mark, in
Vim's order (`'`, `a`–`z`, `A`–`Z`, then `"`, `[`, `]`, `^`, `<`, `>`, where
set). The text column shows the line's text for marks in the current buffer
and the file path for marks elsewhere, as Vim does. It includes the special
marks and the local marks of a buffer without a file, which bookmarks don't
hold. `:marks {names}` lists only the named marks, and `E283` reports that
none match. Each row's line action jumps to its mark, through the same path
as `` ` ``. The tab is a snapshot: running `:marks` again replaces it.

## Exclusions

- Project identity in the categories (D263).
- Bookmarks in untitled buffers or non-file resources: they need a URI.
- Naming bookmarks outside Vim, mnemonic keys, and bookmark groups or folders.
- A Search Everywhere tab: its tabs are fixed in that package.
- Dragging rows to reorder, and setting a bookmark by clicking the gutter.

## Deferred decisions

- None.

## Checkpoints

### 1. In-session bookmarks ✅

Deliverables:

- The `@knot/bookmarks` package, registered in `knot-ext-workbench`'s build,
  defines `bookmark.marker` and adds `bookmarks.toggle`, `bookmarks.remove`,
  `bookmarks.next`, `bookmarks.previous`, and `bookmarks.open` with their keys.
- Bookmarks in memory: marks, gutter contributions with the click to remove,
  and dropped bookmarks when their line is deleted. The model already has the
  identity rules for named bookmarks, so later checkpoints only add callers.

Validation:

- TypeScript unit tests for the pure parts: identity rules for unnamed,
  lowercase, and uppercase bookmarks, the next and previous order, and
  categorization.
- Real-editor tests in `crates/knot-ext-workbench/tests/workbench/bookmarks.rs`:
  - toggle adds and removes the gutter dot, and a click removes it;
  - a bookmark follows an inserted line above it, and deleting its line drops
    it;
  - next and previous wrap.

Review gate: run `bookmarks.toggle`, `bookmarks.next`, and `bookmarks.previous`
on a few lines, edit around them, and click a dot.

Implementation context:

- Add `extensions/@knot/bookmarks/` (`knot.jsonc`, `tsconfig.json`,
  `src/main.ts`, `src/extension.ts`, `src/model.ts`, `test/`), mirroring
  `extensions/@knot/outline/` for layout and `word-highlight` for
  contribution sets.
- Add `"bookmarks"` to `crates/knot-ext-workbench/build.rs` and a test module
  to `crates/knot-ext-workbench/tests/workbench/main.rs`, mirroring
  `outline.rs`.
- Colors: `themes.defineColor`, as in `extensions/@knot/diff/src/colors.ts`.
  Keys: `keymaps.bind`, as in `extensions/@knot/diff/src/extension.ts`.
- Marks: `Buffer.createMark` and `Buffer.contributions` in
  `crates/knot-host/src/js/knot.d.ts`. The `InvalidRange` handling of an empty
  buffer follows `markAt` in `extensions/@knot/vim/src/normal.ts`.

### 2. Persistent bookmarks

Deliverables:

- The storage record, recreating bookmarks when their document opens,
  clamping, write-back of positions and line text (save, close, debounced
  edits, bookmark changes), and URI moves, as in
  [Design](#package-and-model).

Validation:

- TypeScript unit tests for record parsing and clamping.
- Real-editor tests:
  - closing and reopening a document, and reloading the package, restores a
    bookmark;
  - a bookmark moved by unsaved edits is restored at its moved line after a
    reload;
  - a changed shorter file clamps it;
  - Save As and a rename move it.

Review gate: toggle bookmarks, edit around them, close and reopen the file,
rename it, then restart Knot.

Implementation context:

- Tracking and moves: `documents.track` and `workbench.observe`'s
  `documentMoved`, as `extensions/@knot/projects/src/tracking.ts` uses them.
  Storage: as in `extensions/@knot/projects/src/registry.ts`.

### 3. Bookmarks tool window

Deliverables:

- A `bookmarks` tree view in `rightBottom`, hidden by default, with the three
  [category](#categories) groups. The last two contain file items (with file
  icons through `{ file: name }`), and every category has line rows ("`12` ·
  text", plus the name for Vim marks). Activation runs `bookmarks.open`, a row
  action runs `bookmarks.remove`, and each group's action runs
  `bookmarks.remove-all` for its category.
- The tree updates on every bookmark change, on a window's active editor
  changing, and on root changes.

Validation:

- Real-editor tests: rows in each category for bookmarks in the active file,
  another workspace file, and a file outside the roots; the categories moving
  when focus moves to another file; activation opening the line; row and
  group removal; and the tree updating after a toggle in an editor.

Review gate: open the Bookmarks tool window, switch between files, activate
and remove rows, and clear a category.

Implementation context:

- `workbench.registerView` with a tree provider, `kind: "group"` rows, and
  `view.invalidate`, following the active editor as
  `extensions/@knot/outline/src/extension.ts` does. Use `workspaces.get` for
  roots.

### 4. Bookmarks picker

Deliverables:

- `bookmarks.show` with its key opens a picker with the three
  [category](#categories) sections. Rows show the line text, with `file:line`
  as the description and the name for Vim marks. `onHighlight` previews the bookmark in a preview tab, Enter
  opens it, and Remove is a row action that reopens the picker with the same
  query.

Validation:

- Real-editor tests: rows per section, selection opening the line, and the
  Remove action.

Review gate: run `bookmarks.show`, filter across sections, preview, open, and
remove.

Implementation context:

- `workbench.showPicker` with `sections`, `items`, `actions`, and `onHighlight`
  (`docs/extension-api/ui.md`). The preview follows the Line tab of
  `extensions/@knot/search-everywhere/src/`.

### 5. Vim marks as bookmarks

Deliverables:

- The `bookmarks` contract (`contract` in the manifest) and its provider.
- `@knot/vim` requires `@knot/bookmarks`, drops `globalMarks`, and routes
  letter marks in files through the contract, keeping the local fallback, as
  in [Vim contract](#vim-contract).
- Named bookmarks show their name in the gutter hover, tool window, and
  picker.
- D152 is removed from the roadmap.

Validation:

- Vim behavior cases in `extensions/@knot/vim/test/cases/marks.jsonc` keep
  passing, and new cases cover lowercase marks in an untitled buffer.
- Real-editor tests: `ma` in two files creates two "a" bookmarks and `mA` one
  global "A", all visible in the tool window; `'a` and `d'a` work after a
  package reload; `'A` from another file and after closing the file opens it;
  and `mA` elsewhere moves it.

Review gate: with `vim.enabled`, set `ma`, `mA`, and `mB` in two files, close
one, jump with `'A` and `` `B ``, restart and use `'a`, and check the
Bookmarks tool window throughout.

Implementation context:

- Contract: mirror `extensions/@knot/search-everywhere/src/contract.ts` and its
  manifest `contract` entry. Vim's consumer side mirrors its use of
  `@knot/search-everywhere` (`extensions/@knot/vim/src/search-everywhere.d.ts`).
- Vim seams: `marks` and `globalMarks` in `extensions/@knot/vim/src/normal.ts`
  (the `State` shared type, mark reading, `setMarkAt`, and the cross-document
  branch of `motion`) and `extensions/@knot/vim/src/extension.ts` (creation,
  disposal, per-document cleanup, `jumpToDocument`).

### 6. Mark Ex commands

Deliverables:

- `:delmarks` and `:delmarks!`, as in [Vim contract](#vim-contract).
- `:marks` and `:marks {names}` as in [`:marks`](#marks), with the tab's line
  actions jumping to the mark, and the contract's `list()`.

Validation:

- Parser cases for both commands in `extensions/@knot/vim/test/ex.test.ts`,
  and unit tests for rendering the `:marks` rows from a list of marks (order,
  columns, path versus text, filtering, `E283`).
- Vim behavior cases in `extensions/@knot/vim/test/cases/marks.jsonc` for
  `:delmarks` with lists, ranges, `!`, and `E475`.
- Real-editor tests: `:delmarks a A` removes both bookmarks; `:marks` after
  setting lowercase, uppercase, and special marks in two files lists them, and
  Enter on a row in another file opens it at the mark.

Review gate: with `vim.enabled`, set a few marks in two files, run `:marks`
and `:marks aA`, jump from rows, then `:delmarks a-c` and check the Bookmarks
tool window.

Implementation context:

- Parsing: the name table and parser in `extensions/@knot/vim/src/ex.ts`
  (mirror `sort`'s parsing); execution in `runEx` in
  `extensions/@knot/vim/src/command-line.ts`.
- `:marks` mirrors the composite and read-only buffer of
  `extensions/@knot/search/src/resultsTab.ts` (`buffer.setText(text, {
  lineActions })` and a line-action command).

### 7. Documentation

Deliverables:

- Add `@knot/bookmarks` to the bundled packages in `docs/architecture/`
  (wherever bundled workbench packages are listed), and its contract to the
  table in `docs/extension-api/packages.md`.
- Add a "Bookmarks" decision to `docs/decisions/bundled-packages.md` and its
  index: line bookmarks as marks and contributions in a package, categories
  by current file and roots until D263, a tool window beside the picker, and
  Vim letter marks stored as named bookmarks with a local fallback for
  buffers without a file.
- Update the Vim decision's mention of marks. Remove D267 from the roadmap and delete this plan.

Validation: `just check`.

Review gate: read the doc diff.
