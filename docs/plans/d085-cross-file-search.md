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

## Decided at checkpoint 4

- Whether the picker gets native option toggles or another way to set them.
- Whether the popup streams results or answers each query with a capped set.
- Whether unsaved documents are searched from their buffers.
- Whether each excluded item becomes a roadmap item.

## Checkpoints

### 1. Native scanner prototype and benchmark ✅

Go for the native scanner. `files::search_text` (`files/text_search.rs`)
matches on ripgrep's library crates, and files are read through the provider
operation `visit_files`, which the local provider runs on rayon workers;
reading each file as its own provider `read` took 3.5 s warm, lost to thread
handoffs through the I/O pool. Results agree with `rg --hidden -g '!.git'`
except for symlinked files, which the walk includes.

Warm, on a 97,390-file kernel checkout (Apple Silicon, 10 cores), `just
grep-bench` shows 1.54–1.56 s against `rg --json`'s 1.07 s (1.4–1.5×) for
literal, case-insensitive, whole-word, and regex searches, including a 0.30 s
walk; without the walk, as the file index allows, about 1.15×. Cold numbers
were not taken (`just grep-bench-cold`). Peak memory is 130–185 MiB against
13 MiB, deferred to D253.

### 2. Popup prototype

Implemented; the review gate is pending. `files.searchText` searches several
roots with one line limit, through the file index where it covers a root.
The picker gained two native features for it: an `onQuery` answer may bring
its own sections (a header per file), and `toggles` beside the field whose
state travels with each query (`picker.toggle`, bound to ⌥⌘C/W/R by the
package). `@knot/search` registers Find in Files (⌘⇧F), lists up to 200
lines, and opens a match selected. Limitation: a sectioned picker lays out
every row without virtualization, which the 200-line cap keeps cheap.

Deliverables: a `knot.files` text search operation over the workspace roots,
and a `@knot/search` package with a Find in Files command. It opens a picker
with `onQuery` showing file sections and match rows with highlighted ranges;
Enter opens the file at the match. Option toggles are prototyped in the
picker.

Validation: an extension test of the operation and of opening a match;
prototype-level otherwise.

Review gate: the user tries the popup on real projects (`Find in Files` from
the palette) and settles the "Decided at checkpoint 4" points.

Implementation context: the operation goes in
`src/app/extensions/host/handlers.rs` beside `search_files` (`searchFiles`),
declared in `crates/knot-host/src/js/knot.d.ts` under `files`. The package
goes in `extensions/@knot/search`, built through `crates/knot-ext-workbench`
like `@knot/search-everywhere`. Mirror that package's `onQuery` and section
rows (`extensions/@knot/search-everywhere/src/searchEverywhere.ts`, `rows.ts`,
`location.ts` for opening at a position). Picker rendering is in
`src/app/picker.rs`, with transient plumbing in `src/app/transient.rs`.

### 3. One find implementation

Deliverables: one compiled query, built from a pattern and `FindOptions` on
grep-regex's `RegexMatcher`, serves both buffer find and the file scanner.
`FindOptions` is the only matching options type; the scanner's include and
exclude globs become a separate file filter argument. One function yields the
matches in a text, applying whole words by the editor's word classes and
`per_line`. Buffers compile it so a regular expression can span lines; files
compile it with a line terminator for grep-searcher, so a pattern that needs a
line break is invalid there. `BufferModel::find` and `replace_matches` use it,
with replacement templates over grep-matcher's captures, and the hand-written
literal matcher and its case fold go away: case-insensitive literals fold as
the regex engine does.

Validation: the existing find and replace tests pass, adjusted only where the
engine's case folding differs, and the text search tests pass unchanged.

Review gate: the user reviews the unified implementation.

Implementation context: `crates/knot-model/src/buffer/find.rs` and
`crates/knot-model/src/files/text_search.rs`; move the query to its own module
if both callers make that clearer.

### 4. Decide the final shape

Deliverables: this plan updated with the decisions, and the later checkpoints
adjusted. Add any deferred items to the roadmap.

Review gate: the user approves the revised plan.

### 5. Generated text view (D027 slice)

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

### 6. Results tab and search bar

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
editor for globs, and the generated view from checkpoint 5. Mirror the
`@knot/find` toggles (`extensions/@knot/find/src/extension.ts`).

### 7. Hardening and docs

Deliverables: cancellation of superseded searches end to end, limits and
long-line trimming, the checkpoint 4 choices on unsaved documents and
streaming, and documentation. That covers the architecture references
(documents and persistence, semantic UI), a decision entry for the native
scanner and the generated view, and the updated ignore-policy decision.

Review gate: `just check`, and the user's final pass.
