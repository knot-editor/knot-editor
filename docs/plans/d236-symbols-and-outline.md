# D236 — Symbols and outline from the syntax tree

Status: 🚧 approved, not started. Source: [roadmap D236](../roadmap.md),
part of the [public launch](launch.md).

## Outcome

Without a language server, a user can list and jump to the functions, types,
and headings of the current file: a Symbols tab in Search Everywhere (Go to
Symbol, Cmd+Shift+O, or an `@` query) that previews each symbol as it is
highlighted, an outline tool window that follows the caret, and breadcrumb
segments for the symbols around the caret.

## Design

### One source of symbols, read asynchronously

Consumers read a document's symbols through one asynchronous read and one
change notification, and never learn where the symbols came from. Today the
only source is native: a per-language `symbols` query run over the syntax
tree. D067 adds language servers behind the same read, as a Knot-defined
contract per language served like `paste.<languageId>`: the latest
registration for the document's language answers, and the tree-sitter symbols
answer when none serves it or it fails. That contract is not built now,
because nothing would serve it; what keeps D067 from changing consumers is
that they already treat symbols as asynchronous and revision-tagged. This
mirrors Emacs, where imenu takes eglot's symbols when a server runs and
tree-sitter's otherwise.

A symbol is shaped like a language server's document symbol: name, kind,
full range, name range, and children. The type lives in `knot-model`.

### Queries follow tree-sitter tags

`queries.symbols` uses the [tree-sitter tags](https://tree-sitter.github.io/tree-sitter/4-code-navigation.html)
convention, as Helix and GitHub do and as upstream grammars ship in
`tags.scm`: a node captured as `@definition.<kind>` is a symbol, and its
`@name` capture is the name. `@reference.*` captures are ignored, so upstream
files adapt with light edits. Nesting comes from containment of the definition
nodes. Only the document's own language contributes, not injected layers.

Kinds are one Knot list that covers language servers' symbol kinds and the
tags kinds that have no equivalent (such as `macro`), plus what non-code
languages need (Markdown headings, TOML tables), so both sources map onto it
without loss. An unknown kind fails the query like any other invalid query.
Each kind paints the icon `symbol.<kind>` from the native icon table, as
completion kinds do.

Rust's upstream tags have no `impl` blocks; Knot's query captures an `impl` as
a symbol named after its type, so methods nest under it.

### Surfaces

- **Go to Symbol** is a Symbols tab in `@knot/search-everywhere`, beside the
  Line tab: `editor.go-to-symbol` (Cmd+Shift+O) opens it, and an `@` prefix in
  any tab jumps to it, as in VS Code. Rows show the kind's icon, the name, and
  the containing symbols; on an empty query they are in document order.
  Highlighting a row moves the caret to it, as the Line tab does, Enter keeps
  it, and dismissal restores the caret.
- **The outline** is a new bundled package, `@knot/outline`, in
  `knot-ext-workbench`: an extension tree in a tool window showing the symbols
  of the active editor's document. Activation jumps to a symbol, the tree
  reveals the innermost symbol around the caret as it moves, and it refreshes
  on the change notification.
- **Breadcrumbs** gain native segments after the file's: the chain of symbols
  around the caret. A segment's dropdown lists its siblings with folders'
  nesting behavior for children, through the existing `PopupStack`.

## Exclusions

- Workspace-wide symbols, which need an index of unopened files.
- Language servers and the symbols provider contract (D067).
- Symbols for JSON, YAML, XML, HTML, CSS, and SQL, and symbols from injected
  layers.
- Outline sorting, filtering, and a follow-cursor toggle.

## Deferred decisions

- The exact kind list, settled in checkpoint 1's review.
- The outline's default tool-window placement, settled in checkpoint 5.

## Checkpoints

### 1. Native symbol query and model

✅ Implemented; awaiting the review gate. The kind list is `SymbolKind` in
`crates/knot-model/src/syntax/symbols.rs`; Rust's `impl` is kind
`implementation`.

Deliverables: `queries.symbols` in language registration, compiled beside
`folds` and validated the same way (an invalid query reports
`query: "symbols"`); the symbol type and kind list; the symbols of a syntax
state, nested by containment, computed from the current tree; `symbol.<kind>`
icons in the native table.

Validation: `knot-model` syntax tests for captures, names, nesting, ignored
references, unknown kinds, root-layer only, and empty or missing queries;
language registry tests for the new query.

Review gate: the kind list and the query shape on a Rust sample.

**Implementation context**: mirror `crates/knot-model/src/syntax/fold.rs`
(`FoldQuery`, `SyntaxQuery::Folds`, `with_folds` in `syntax.rs`) with a new
`syntax/symbols.rs`. Add `symbols` to the queries struct in
`crates/knot-model/src/languages.rs`, to the language registration types in
`crates/knot-protocol/src/lib.rs`, and to `queries` in
`crates/knot-host/src/js/knot.d.ts` (and the `SyntaxQuery` names listed
there). Kind icons go beside `completion.*` in
`crates/knot-model/src/icons.rs`. Document the query in
`docs/extension-api/languages-and-themes.md`.

### 2. Bundled symbol queries

Deliverables: `symbols` queries adapted from upstream `tags.scm` for Rust
(with `impl`), Python, Go, Java, TypeScript, TSX, JavaScript, and shell
script; Markdown headings nested by section; TOML tables.

Validation: one test per language in `knot-ext-languages` asserting the
symbol tree of a representative sample.

Review gate: the trees of the samples.

**Implementation context**: each `extensions/@knot/language-*/src/queries/`
gains a `symbols.ts` beside `folds.ts`, wired in its `languages.ts`. Tests go
in a new `crates/knot-ext-languages/tests/languages/symbols.rs`, registered in
`main.rs`, mirroring `folds.rs`.

### 3. Symbols API

Deliverables: `documents.symbols(id)` resolving to the symbols and the
revision they describe, and a coalesced change notification that fires when a
document's symbols may have changed (after the syntax tree catches up with an
edit, including a background parse, or the language changes). Ranges are
byte ranges like the rest of the API.

Validation: model tests for conversion; product tests of the read, the
notification after an edit and after a language change, closed documents, and
teardown.

Review gate: the API reads naturally for the picker and outline.

**Implementation context**: mirror the editor folds read and its
watch/acknowledge notification (`editor_folds`, `watch_editor_folds`,
`acknowledge_editor_folds` in `src/app/extensions/host/handlers.rs` and
`host.rs`, `FoldsChanged` in `knot-protocol`), keyed by document instead of
editor; product tests beside `src/app/product/tests/editor_api.rs`. Document
it in `docs/extension-api/` and `docs/architecture/editor-and-languages.md`.

### 4. Go to Symbol

Deliverables: the Symbols tab, `editor.go-to-symbol` with Cmd+Shift+O in the
Knot preset, the `@` prefix, preview on highlight, and caret restore on
dismissal. Unavailable without an editor.

Validation: `@knot/search-everywhere` tests for rows, order, matching, the
prefix, preview, accept, and dismissal.

Review gate: `editor.go-to-symbol` on a Rust and a Markdown file.

**Implementation context**: `extensions/@knot/search-everywhere/src/searchEverywhere.ts`
(the Line tab, `parseQuery`, `goToLine`) and `extension.ts` (command
registration); keymap in `src/app/commands/keymaps/presets.rs`; tests in
`extensions/@knot/search-everywhere/test/extension.test.ts`.

### 5. Outline tool window

Deliverables: `@knot/outline` with its tree view, tool icon, jump on
activation, caret following, refresh on change, and a message row when the
active editor has no symbols or there is no editor.

Validation: package tests for the tree, activation, following the caret, and
refresh; a product test that the bundled package starts.

Review gate: the outline beside a Rust file while editing and moving the
caret; decide its placement.

**Implementation context**: mirror `extensions/@knot/explorer` (manifest
`knot.jsonc`, `workbench.registerView` with `content.kind: "tree"` and
`placement`, `ViewRegistration.reveal`); add the package to
`crates/knot-ext-workbench/build.rs`. Follow the active editor with
`workbench.observe` and the caret with `onDidChangeSelection`.

### 6. Breadcrumb symbol segments

Deliverables: segments for the symbols around the caret after the file's,
updated as the caret moves and as symbols change; a segment's dropdown lists
its siblings, nests children, and jumps on Enter or click; Jump to Breadcrumbs
and Left/Right reach the symbol segments. The strip keeps the last symbols
until newer ones arrive, so it never flickers while a parse runs.

Validation: `knot_model::breadcrumbs` tests for the symbol chain; window tests
for the dropdown and jumping.

Review gate: breadcrumbs while moving through a Rust file; then update
`docs/decisions/semantic-ui.md` and the decisions index with the validated
choices (one asynchronous symbols source with a native fallback, tags
queries), and close the plan.

**Implementation context**: `crates/knot-model/src/breadcrumbs.rs` (segments),
`crates/knot-model/src/popup_list.rs` (`PopupStack`), and
`src/app/product/breadcrumbs.rs` (dropdown, Jump to Breadcrumbs); the
breadcrumbs section of `docs/architecture/editor-and-languages.md`.
