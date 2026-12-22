# Core and buffer models

Part of the [architecture](../architecture.md). Design rationale is recorded in
[decisions](../decisions.md); deferred work lives in [roadmap](../roadmap.md).

## Core editor model

`knot-core` contains:

- `TextBuffer`: UTF-8 text, stable positions, line lookup, and the primitive
  edit log, implemented as a stable-ID piece tree.
- `AnchoredRangeStore`: stable range geometry without feature, source, or
  presentation metadata.
- `EditTransaction`: one reversible group of primitive edits, not an undo
  history manager.

Anchored ranges consume the buffer edit stream:

```text
TextBuffer mutation
        |
        v
BufferEdit log
        |
        v
AnchoredRangeStore::stabilize
```

## Application buffer ownership

gpui's foreground thread exclusively owns editor state. `BufferModel`
(`knot-model`) is plain data with plain tests; the application holds each one
in a `Buffer` entity (`src/app/model.rs`) that observers watch and that runs
the model's background syntax parses.

Each `BufferModel` owns:

- one `TextBuffer`;
- an application-level editable or read-only access policy;
- one shared `AnchoredRangeStore`;
- one document-local linear undo and redo history;
- source-owned semantic editor contributions;
- an optional language ID, explicit or detected, and the `SyntaxState` it
  resolves to;
- open/closed lifecycle and public revision;
- at most one immutable UTF-16 snapshot cache entry.

Presentation metadata stays in the application and refers to core range IDs. A model
commit advances the public revision once and invalidates the snapshot cache;
the caller that committed notifies the `Buffer` entity, which reaches every
observing view. The model also records the line range each of
its recent revisions replaced, as a `LineChange` that also names the bytes
changed when the change stays within one line, so a view that lays lines
out, such as a wrapping editor, composes the changes since the revision it
last followed and updates only those lines, or every line when it fell behind
the retained history. All text mutation paths enforce the model's
access policy; read-only models still permit snapshots, view anchors,
contributions, and closure. `knot-core`'s `TextBuffer` remains unconditionally mutable.

Extension buffer proxies remain usable independently of subscription and
contribution ownership. Closed models reject transport access even when retained
by stale views. Disposal, cancellation, and host release follow the shared
[host lifecycle](extension-host.md#disposal-cancellation-and-teardown).

## Stable positions and edit behavior

- Text offsets and ranges are half-open UTF-8 byte ranges. Presentation layers
  handle grapheme-aware behavior. Protocol field names identify byte offsets
  explicitly.
- A `Position` identifies a piece and offset. Splits preserve the left piece ID
  and allocate a right piece ID; edit-log records repair affected stale
  positions. Unrelated positions require no work.
- Pieces live in a persistent B-tree whose nodes summarize their subtree's
  bytes, line breaks, and UTF-16 units. Offset, line, and UTF-16 lookups and
  edits are O(log pieces), so a buffer with many thousands of pieces edits and
  answers queries as fast as a fresh one.
- There is no document-wide line table. The original text and each add chunk
  keep their own line starts as byte and UTF-16 offsets, and a piece caches
  its break count and UTF-16 length, so views and platform text input convert
  positions without scanning the document.
- Each piece carries a locator, an ordering key fixed at creation that
  increases in text order. The foreground buffer maps piece IDs to locators,
  so resolving a `Position` is a map lookup plus a tree seek, not a walk.
- Inserted backing storage is append-only. Contiguous typing extends the piece
  at the end of the add buffer instead of adding one per keystroke.
- The original text and sealed add-buffer chunks are shared `Arc<str>`s and
  tree nodes are copy-on-write, so an immutable `Send` `TextSnapshot` clones
  the tree root and copies only the unsealed tail. Readers off the foreground
  use snapshots instead of the live buffer.
- Each primitive edit records its start and old and new end as line and
  byte-column points as well as byte offsets, because a later primitive in
  the same commit makes them unrecoverable; syntax trees are edited with them.
- Edit-log sequence numbers are monotonic. `BufferModel` discards entries once
  its anchored-range store and syntax state have consumed them, so the
  retained log holds at most one commit.

## Text search

`BufferModel::find` (`crates/knot-model/src/buffer/find.rs`) matches a query
over the buffer text, optionally within a byte range, in order and without
overlap. The query compiles once (`FindQuery`, `buffer/query.rs`) to a
grep-regex matcher that the file text search shares, so both fold case the way
the regex engine does unless `caseSensitive`. A literal query is escaped
text. With `regex` the query is a Rust `regex` pattern in multi-line mode (`^`
and `$` at line boundaries, `\n` across lines in a buffer);
empty matches are kept and the search resumes one character after one, and an
invalid pattern fails with the parser's message. Anchors and `\b` at a range
edge are judged against the buffer text just outside it, as `wholeWord` is.
`perLine` keeps at most one match starting on each line; after a match that
spans lines, the line it ends on is a candidate again, past the match's end.
`wholeWord` requires non-word characters, in the editor's word classes, on both
sides of a match. The result carries the searched revision, the byte ranges, and
whether more matches follow a limit that defaults to 1,000 and is capped at
100,000. There is no reverse search: a caller wanting the matches before a
point searches the range before it.

`BufferModel::replace_matches` builds the edits that replace those matches, and
`find_and_replace` commits them as one revision-checked batch, one undo step
(`limit` defaults to every match up to the cap). A literal replacement is
inserted as typed; a pattern's expands `$1`, `${name}` and `$$` from the match's
groups (a missing group is empty) and `\n`, `\t` and `\\`; `\u` and `\l`
change the next character to upper or lower case, `\U` and `\L` everything up
to `\E` or `\e` or the replacement's end, over literal text and groups alike.
Nothing is committed when no
match changes the text.

## Line diff

`knot_model::diff::line_hunks` (`crates/knot-model/src/diff.rs`) compares two
texts by line with imara-diff's Histogram algorithm and its line
post-processing, and returns ascending, disjoint hunks of 0-based, half-open
line ranges. Lines compare exactly, terminators included; with
`ignore_whitespace` they compare by their non-whitespace characters, which also
ignores `\r\n` against `\n`, so lines differing only in whitespace fall inside
no hunk. External reload maps the hunks to minimal byte edits, and the
extension API's `diff` returns them for two strings or buffers: buffer sides
are copied on the foreground and the comparison runs on the background
executor, so a buffer's text never crosses the extension boundary.

With `inline`, `diff` also reports the changed words inside each replacement
hunk of at most 100 lines per side (`hunk_inline_ranges`). The hunk's text on
each side is split into tokens (a run of Unicode alphanumerics and `_`, a run of
whitespace, a line break, or any other character) and diffed with Histogram. The
changed tokens become byte ranges absolute in each side's text, merged and split
at line breaks; with `ignore_whitespace`, whitespace tokens are neither compared
nor highlighted. Insertions, removals, and larger hunks have no ranges, and
text one side merely lacks has no range there.

## Anchored ranges

- `AnchoredRangeStore` owns stable range geometry only. Each endpoint is a
  `Position`; an insert exactly at an endpoint moves it past the inserted text,
  so a range excludes text inserted at its start and includes text inserted at
  its end.
- Stabilization consumes one authoritative buffer edit stream. It repairs only
  affected endpoints; untouched ranges retain stable tokens.
- A fully consumed anchored range is removed. Undoing text does not revive it;
  provider-derived state may be republished under a new ID.
- An extension mark is a zero-width anchored range owned by one extension
  lifecycle and addressed by a model-local ID; it resolves to the range's start,
  is gone once consumed, and is released with its lifecycle or on request.

## Syntax state

Parsing is a native buffer mechanic, like shaping, so it follows every commit
synchronously and painting never calls JavaScript. A buffer with a resolved
language owns one `SyntaxState`: a tree of tree-sitter parse layers, with the
buffer's language at the root and every injected region (a Markdown fence, an
HTML `<script>`) nested beneath its host, up to a fixed depth.

```text
BufferModel commit
        |
BufferEdit log ---> AnchoredRangeStore::stabilize
        |
        +---------> SyntaxState: edit the root tree, reparse within a
                    1 ms foreground budget
                            |
                    out of budget: BackgroundParse over a TextSnapshot
                            |
                    a commit cancels a reparse; foreground: rebase a first
                    parse over later edits, or reject for a replaced state
```

- The model feeds the syntax state in the same step that stabilizes anchors,
  so node positions describe the current text even before a reparse. Commit
  paths need no gpui context: on every notification the `Buffer` entity asks
  the model for a parse job when the tree lags, runs it off the foreground,
  and hands the result back to the model, which accepts, rebases, or rejects
  it.
- While a background parse runs, highlights come from the edited previous
  trees. A commit cancels a running reparse, so the next one starts from the
  current text. A first parse runs on instead, so typing cannot starve it: its
  result is edited forward and reparsed. One for a replaced or closed state is
  dropped, and replacing or dropping a state cancels its parse.
- A parse that nests a syntax error more than 1,000 levels deep is rejected:
  the layer keeps its edited previous tree, or none, and the text counts as
  parsed until the next edit. Some grammars recover from one stray token by
  nesting the rest of the file a level per item, and every query would walk
  that depth (tree-sitter's query cursor returns nothing past about 65,000).
- A reparse reruns a layer's injection query only over its changed and edited
  ranges, and an injection found again where a stale one of the same
  language was reuses its tree, so typing inside a fence stays incremental.
- An edit touches only the root layer's tree. Each injection applies the
  edits it is behind when something reads or reparses it, so the cost of a
  commit does not grow with the number of layers, and layers are shared
  between the state and a background parse until one of them changes.
- A foreground attempt that runs out of budget makes the state skip the
  foreground until a background parse finishes within that budget, so a
  document whose reparse never fits goes straight to the background.
- Text over 1 MB (`WINDOWED_SYNTAX_LEN`, `buffer/window.rs`) parses only
  a window, so its tree stays a few megabytes rather than tens per source
  megabyte. Each editor reports the bytes it shows as it lays out; the
  window is their union plus 64 KB on each side, one span of the root tree's
  included ranges per editor area, each starting at a line with content at
  column 0, or, inside a line that starts more than a margin earlier, just
  after the last `;` or `}` within that margin, so one minified line windows
  too. Before any editor
  lays out it covers the top. The window moves
  when an editor shows text within 32 KB of its edge, or a span serves no
  editor (one closed); edits shift it like the tree. Outside the window
  there are no highlights, and brackets, indentation, and the syntax family
  behave as with no syntax; folds come from indentation.
- Each state has a globally unique generation that advances when its trees
  change; views cache visible-range highlight queries by it.
- Which language a buffer parses is application policy: the
  [language registry](editor-and-languages.md#syntax-highlighting-and-languages)
  replaces the state whenever the resolved language changes.

## Reversible edits

- Undo and redo use ordinary `TextBuffer` mutations in reverse and forward
  order. They preserve the normal edit-log and anchored-range paths rather than
  restoring internal piece identities.
- Transactions bind to one buffer instance and edit sequence. Out-of-band
  mutation and invalid state transitions are programmer errors. The history
  manager may re-stamp a transaction after an adjacent entry restores the exact
  preceding text state, while retaining the buffer-identity check.
- `BufferModel` stores undo and redo entries as `EditTransaction`s. Replay is a
  normal public model commit: it stabilizes anchors, advances the revision,
  invalidates snapshots, and publishes one text edit covering the replayed
  primitives, read from the replaced span only, before its caller
  notifies observing views. A separate content identity follows history replay so
  documents can recognize a return to a saved state without making public
  revisions non-monotonic.
- Typing and directional deletion group by originating editor interaction and
  a short elapsed-time boundary, and typed line breaks start a new group. Cursor or selection movement, focus transfer,
  paste, other explicit commands, and a change of editor or edit kind end the
  current group. A forward edit after undo clears redo.
- An extension can hold one undo group open on a buffer. Every commit while it
  is open, whatever its source, joins a single history entry, and grouping
  breaks from caret moves and commands do not end it. The entry takes the
  opening editor's selection when the group opens and when it ends as its view
  snapshots, so the extension's own edit batches, which record no view, still
  restore the caret; when undo ends the group first, the last view-recording
  commit stands in for the end. Undo, redo, ending the group, and closing the
  buffer end it, so no group survives replay.
- An adjustment that belongs to the edit before it, such as the indentation
  a line break receives once the tree covers it, amends the last history
  entry rather than adding one. The amend is still a public commit with its
  own revision; a typing group it precedes keeps growing at its shifted
  position.
- An editor-originated history entry records byte-offset caret and selection
  snapshots for that view. Undo restores the group's initial snapshot and redo
  its final snapshot in the originating view, even when replay is invoked from
  another view. Other views retain their independently anchored positions, and
  history does not retain view entities after closure. Restoration is revision
  gated so a newer edit supersedes an unobserved replay snapshot.
- History trees, history persistence, and persistent view-state restoration
  across restarts remain deferred.
