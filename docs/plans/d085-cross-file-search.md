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
  `onQuery`: a section per file, match ranges, native toggles for case, whole
  word, and regular expressions, and Enter to open at the match. It answers
  each query with a capped set rather than streaming. Cmd+Enter escalates to
  a results tab for the same query and toggles, with no new search to set
  up: the tab has a much larger limit, its caret starts on the match the
  popup highlighted, and its bar starts filled in. A footer under the popup's
  rows says so ("⌘↵ Open results in a tab · 200 of 1,234 matches"). Cmd+Enter
  on an empty query opens a tab with its bar focused. Each Cmd+Enter opens
  its own tab, and nothing leads from a tab back to the popup.
- **Unsaved documents count.** Open documents with unsaved edits are searched
  from their buffers, in place of their stored files.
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

- Zed-style excerpts with context lines and per-file syntax highlighting
  (D255).
- A preview pane in the popup (spike in D256).
- Replace across files (D254).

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

### 2. Popup prototype ✅

Find in Files (⌘⇧F) in the bundled `@knot/search` package, over the
`files.searchText` operation, which uses the file index where it covers a
root. It needed two picker features, now in the public API and
[semantic UI](../architecture/semantic-ui.md): `onQuery` answers that bring
their own sections, and `toggles` beside the field (`picker.toggle`). The
popup lists up to 200 lines. Limitation: a sectioned picker lays out every row
without virtualization, which the cap keeps cheap.

### 3. One find implementation ✅

Buffer find and the file scanner share one `FindQuery` over grep-regex's
`RegexMatcher` (see [text search](../architecture/core-and-buffers.md#text-search)).
A regular expression match in a scoped buffer range cannot run past the range,
and is dropped rather than shortened.

### 4. Generated text view (D027 slice) ✅

A read-only package buffer in a composite editor member, whose lines carry
commands given to `ExtensionBuffer.setText` (`lineActions`); a click that
selects nothing or Enter runs them, Enter through the native `lineAction` key
context, which outranks Vim's. Match decorations are ordinary contributions.
See [generated text](../architecture/semantic-ui.md#generated-text).

### 5. Results tab and search bar ✅

Cmd+Enter in the popup opens a results tab (`@knot/search`,
`resultsTab.ts`): the generated view from checkpoint 4 with an editor bar
for the query, files globs (`!` excludes), and toggles, which searches as it
is typed in. Lines open their match, found again by line text when the file
changed; Refresh, and Next/Previous Result (F4, Shift+F4) through the tab
used last. It needed two API additions: a picker with `acceptsQuery`
settles Cmd+Enter as `{ kind: "query" }`, with `onQuery` answers carrying a
`footer`, and a new bar field may start with `text` (see the
[UI guide](../extension-api/ui.md)). A tab lists up to 10,000 lines.

### 6. Hardening and docs ✅

Open documents with unsaved edits are searched from their buffers; a search
that names a `group` cancels the running one of its group (the popup has one,
each results tab its own); a line is cut to 4,096 bytes. See [workspace text
search](../architecture/documents-and-persistence.md#workspace-text-search) and
its [decision](../decisions/documents-and-persistence.md#workspace-text-search).

### 7. Untitled documents in results

Checkpoint 6 searches unsaved edits of saved files only: an untitled document
has no URI, so the scanner and the result shape cannot name it. Search it too.

- A result file may name an open document by its identity instead of a URI
  (`files.searchText` result, `knot.d.ts`, the host handler). The handler
  collects the text of dirty and untitled documents, and the model scanner
  searches the untitled ones as extra inputs beside the walked files, with the
  same limit, cancellation, and line cutting. They are searched only when the
  filter has no include globs, since globs match paths.
- The package lists such a file in the popup and in a results tab headed
  `[Untitled]`, colored apart from file names; several are numbered in document
  order (`[Untitled]`, `[Untitled 2]`), since every untitled tab is titled
  `Untitled`. A match opens by focusing that document's tab and selecting the
  match, found again by line text when the document changed; a closed document
  opens nothing.
- Tests: the model scan of untitled text, the product test through
  `files.searchText`, the package rows and tab text, and opening a match.

Review gate: `just check`, and the user's final pass. Try: type "andrea" in a
new untitled file, then Find in Files for it, in the popup and in a tab.
Checkpoint 6's final pass moves here, then the plan is removed.
