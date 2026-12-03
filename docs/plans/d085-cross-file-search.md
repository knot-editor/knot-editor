# D085 — Cross-file search

Status: 🚧 approved, not started. Source: D085 in the [roadmap](../roadmap.md).

## Goal

Search the text of every file in the workspace and jump to a match. A popup in
the style of JetBrains' Find in Files shows live results as you type, and a
results tab keeps a search as a read-only buffer (Sublime's "Find Results").
Each search gets its own tab, and a bar on the tab changes its search.

## Chosen design

- **Native scanner, no third-party binary.** Matching runs in `knot-model`
  over the same file walk, file index, and ignore policy that listings and
  `files.search` use, so there is nothing to ship per platform and results
  agree with the explorer. It is built on ripgrep's library crates
  (`grep-searcher`, `grep-regex`) rather than the `rg` binary. Searching is
  parallel, and the target is "really good", within about 2× of `rg`. A
  benchmark decides whether the approach holds (checkpoint 1). This replaces
  the roadmap's `rg` wrapping and the `rg` remark in
  [the workspace ignore policy decision](../decisions/documents-and-persistence.md#workspace-ignore-policy),
  which are updated once the benchmark validates it.
- **Popup first, then a results tab.** The popup is an extension picker with
  `onQuery`: file sections, match ranges, Enter to open at the match, and
  Cmd+Enter to open the results tab. It is prototyped before the final shape
  is fixed (checkpoint 2).
- **Results tab as a generated text view.** A read-only buffer with a header
  line per file and `  42: line text` per match, the matches decorated. It is
  built as the first slice of D027 (interactive generated text views): an
  extension creates and refreshes a view with no persistence identity whose
  lines carry actions. The slice is designed to be D027's first step, not a
  search-specific mechanism. D027 stays open for the magit-style parts.
- **Search bar on the tab.** It reuses the existing layout members: a query
  editor, case, word, and regex toggles, and a files glob field. Changing the
  bar re-searches the tab.
- **Staleness.** A results tab is a snapshot. Refresh re-runs the search, and
  opening a line re-locates the match when the file has changed.
- D054 is not needed: results benefit from being an ordinary editor
  (selection, copy, Vim motions, Find).

## Exclusions

- Zed-style excerpts with context lines and per-file syntax highlighting.
- A preview pane in the popup.
- Replace across files.

## Decided at checkpoint 3

- Whether the picker gets native option toggles or another way to set them.
- Whether the popup streams results or answers each query with a capped set.
- Whether unsaved documents are searched from their buffers.
- Whether each excluded item becomes a roadmap item.

## Checkpoints

### 1. Native scanner prototype and benchmark 🚧 awaiting review

Deliverables: `knot_model::files` text search over the visible files of a
directory, with case, whole-word, and regex options plus include and exclude
globs. It returns each match's file, line number, line text, and byte ranges,
capped at a limit. Files are searched in parallel and binary files are
skipped. A `grep_bench` example times it against `rg` on the same tree,
through hyperfine (`just grep-bench`, `just grep-bench-cold`).

Validation: unit tests for options, globs, ignore policy, binary skipping,
and the limit, over the memory provider. Benchmark numbers on a large real
tree (the kernel checkout used for `walk_bench`), cold and warm, against
`rg --json` with equivalent flags.

Status: ✅ scanner (`files/text_search.rs`) and unit tests; ✅ warm numbers;
cold numbers still to take (`just grep-bench-cold <kernel> EXPORT_SYMBOL_GPL -F`,
needs sudo for `purge`).

- Files are read through a new provider operation, `visit_files`: the local
  provider reads and matches each file on a rayon worker, skipping the stats a
  versioned `read` does. Reading each file as its own provider `read` and
  matching on rayon took 3.5 s warm, dominated by thread handoffs through the
  I/O pool.
- Whole words are judged by the editor's word classes after matching, and
  `$` matches before `\r\n`. A pattern that needs a line break is invalid.
  A glob without a slash matches at any depth, and a glob that matches a
  directory covers the files below it.
- Results agree with `rg --hidden -g '!.git'` except for symlinked files,
  which the walk includes and `rg` does not follow.
- Warm, on a 97,390-file kernel checkout (Apple Silicon, 10 cores, release),
  hyperfine mean of 5 runs, including the 0.30 s walk:

  | Search | knot | rg | Ratio |
  | --- | --- | --- | --- |
  | `-F EXPORT_SYMBOL_GPL` | 1.54 s | 1.07 s | 1.4× |
  | `-i -F mutex_lock` | 1.54 s | 1.07 s | 1.4× |
  | `-w -F err` | 1.56 s | 1.07 s | 1.5× |
  | `struct \w+_ops \{` | 1.54 s | 1.08 s | 1.4× |

  Without the walk (the file index supplies the files in the app) the search
  takes about 1.24 s, 1.15× `rg`. Peak memory is 130–185 MiB against `rg`'s
  13 MiB, mostly the walked entries and collected lines.

Review gate: the numbers recorded in this plan; go or no-go on the native
scanner.

Implementation context: add `crates/knot-model/src/files/text_search.rs`
beside `files/search.rs`, exported from `files.rs`. Walk with `files::walk`,
or the `FileIndex` (`files/index.rs`) when it answers, as `files::search` and
`FileIndex::offer` do. Match semantics (word classes, case folding) should
agree with `BufferModel::find` (`crates/knot-model/src/buffer/find.rs`) as far
as line-oriented search allows. Add the crates to the workspace
`Cargo.toml`. Mirror `crates/knot-model/examples/walk_bench.rs` for the
benchmark.

### 2. Popup prototype

Deliverables: a `knot.files` text search operation over the workspace roots,
and a `@knot/search` package with a Find in Files command. It opens a picker
with `onQuery` showing file sections and match rows with highlighted ranges;
Enter opens the file at the match. Option toggles are prototyped in the
picker.

Validation: an extension test of the operation and of opening a match;
prototype-level otherwise.

Review gate: the user tries the popup on real projects (`Find in Files` from
the palette) and settles the "Decided at checkpoint 3" points.

Implementation context: the operation goes in
`src/app/extensions/host/handlers.rs` beside `search_files` (`searchFiles`),
declared in `crates/knot-host/src/js/knot.d.ts` under `files`. The package
goes in `extensions/@knot/search`, built through `crates/knot-ext-workbench`
like `@knot/search-everywhere`. Mirror that package's `onQuery` and section
rows (`extensions/@knot/search-everywhere/src/searchEverywhere.ts`, `rows.ts`,
`location.ts` for opening at a position). Picker rendering is in
`src/app/picker.rs`, with transient plumbing in `src/app/transient.rs`.

### 3. Decide the final shape

Deliverables: this plan updated with the decisions, and the later checkpoints
adjusted. Add any deferred items to the roadmap.

Review gate: the user approves the revised plan.

### 4. Generated text view (D027 slice)

Deliverables: an extension creates a center tab over a private read-only
buffer that it replaces whole, with per-line actions (Enter or click run a
command with the line's arguments), match decorations, and no persistence
identity: no closure prompt, left out of hot exit and Reopen Closed Tab. It
can open as a preview tab.

Validation: model tests for the line-action map across replacements; product
tests for lifecycle (closing, unload, window closure) and activation.

Review gate: a test view opened from `post-init.js` shows lines whose actions
run.

Implementation context: build on contributed text frames (private
`BufferModel` in `EditorView`, [generated text](../architecture/semantic-ui.md#generated-text))
and composite views (`src/app/composite_view.rs`,
`src/app/extensions/host/composites.rs`), which already provide center tabs
without persistence and preview behavior. Keep semantic identities beside the
buffer, as the generated-text design prescribes. Update D027 in the roadmap to
say what remains.

### 5. Results tab and search bar

Deliverables: Cmd+Enter in the popup opens a results tab. A bar on the tab
(query, toggles, glob field) re-searches it. Enter or click on a match opens
it at the match, re-locating it if the file changed. Refresh, and
Next/Previous Result.

Validation: extension tests for rendering results into lines, opening,
re-locating, and re-searching from the bar.

Review gate: the user runs a search, opens the tab, edits a file, and
refreshes.

Implementation context: the tab is a composite whose layout is an editor
member for the query (`gutter: false`), a toolbar with `toggled` actions, an
editor for globs, and the generated view from checkpoint 4. Mirror the
`@knot/find` toggles (`extensions/@knot/find/src/extension.ts`).

### 6. Hardening and docs

Deliverables: cancellation of superseded searches end to end, limits and
long-line trimming, the checkpoint 3 choices on unsaved documents and
streaming, and documentation. That covers the architecture references
(documents and persistence, semantic UI), a decision entry for the native
scanner and the generated view, and the updated ignore-policy decision.

Review gate: `just check`, and the user's final pass.
