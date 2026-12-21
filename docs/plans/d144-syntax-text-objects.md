# D144 — Syntax-tree queries and text objects

Status: 🚧 approved, not started. Source: [roadmap D144](../roadmap.md).
Builds on the language queries in
[editor and languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages).

## Outcome

Vim gains tree-based text objects: `if`/`af` (function), `ic`/`ac` (class),
`ia`/`aa` (argument), and `it`/`at` (tag) from the syntax tree. It also gains
the `]m`/`[m` motions over function starts. Every editor gains native Expand
Selection and Shrink Selection, which walk the syntax tree around the
selection.

## Design

- **Query.** Each language can have an optional `textobjects` query beside
  `folds`, `indents` and `symbols`. Its captures use the
  nvim-treesitter-textobjects names `@function`, `@class`, `@parameter` and
  `@comment`, each with `.inner` and `.outer`. Knot adds its own `@tag.inner`
  and `@tag.outer` for HTML, XML and TSX. Queries are adapted from
  nvim-treesitter-textobjects, which is Apache-2.0 licensed, as the indents
  queries follow nvim-treesitter.
- **Evaluation is native.** Matches come from every layer's tree, so a code
  fence or an injected `<script>` uses its own language. For a byte range and
  an object, the result is the chain of matches that enclose the range,
  innermost first, with both the inner and outer ranges. It also gives the
  start of the next and previous match. Matches are cached per text revision
  and syntax generation on the buffer model, like fold regions.
- **API.** `documents.textObjects(id, range, object)` returns
  `{ revision, matches: { inner, outer }[] }`. `documents.textObjectStarts`
  covers the motions. The objects are a fixed union. No tree-sitter objects,
  node kinds or generic capture reads are exposed. A read waits until the
  syntax tree is current with the text, as symbols notifications do.
- **Vim policy stays in the package.** Counts pick the n-th enclosing match.
  Where there is no enclosing match, the next match on the line is used, as in
  nvim-treesitter-textobjects. A language without a query has no tree objects,
  and `it`/`at` keep Vim's text scan there.
- **Structural selection is native**, because selection is per-editor state.
  Expand Selection grows each selection to the smallest enclosing named node
  over all layers that is strictly larger than the selection. Shrink Selection
  pops back through the expansions. Any other selection change or edit clears
  that stack.

## Exclusions

- A generic syntax node API (`nodeAt`, node kinds, parents) or a generic
  capture read.
- Text objects beyond function, class, parameter, comment and tag, such as
  Helix's test and entry or nvim's loop, conditional and call.
- Language-server selection ranges.

## Deferred decisions

- Default key bindings for Expand/Shrink Selection outside Vim (decided in
  checkpoint 7).

## Checkpoints

### 1. Model: query and evaluator 🚧

Deliverables:
- `textobjects` in the language registration's queries, compiled with the
  others.
- An evaluator that returns the enclosing chain and next and previous starts
  over all layers, cached on the buffer model.
- The Rust `textobjects` query and its `test/cases/textobjects.jsonc`.
- A product case runner. A language with a query must have cases.

Validation:
- Model tests for nesting, injected layers, a range spanning several matches,
  no query, and cache invalidation on edit.
- Rust cases through the runner.

Review gate: `just check`.

**Implementation context:**
- The query field goes in `crates/knot-model/src/languages.rs`, beside
  `symbols` (`with_symbols`).
- The evaluator is new: `crates/knot-model/src/syntax/textobjects.rs`, which
  mirrors `syntax/fold.rs` and `syntax/symbols.rs` for the layer walk.
- The cache is new: `crates/knot-model/src/buffer/textobjects.rs`, which
  mirrors `buffer.rs` `fold_regions` and `buffer/symbols.rs`.
- The case runner is new:
  `crates/knot-ext-languages/tests/languages/textobjects.rs`, which mirrors
  `folds.rs` and `symbols.rs`.
- The query goes in `extensions/@knot/language-rust/src/queries/`, beside
  `folds.ts`, and is wired in `languages.ts`.

**Model:** Opus. A new cross-layer evaluator and its cache invariants.

Decisions:
- Nodes a match captures under one name span from the first to the last,
  replacing nvim's `#make-range!`.
- A match without an inner capture, such as an empty body or a comment, has
  no inner range (`inner` is optional), rather than reusing the outer one.
- The model also answers the nearest outer ends, for `]M`/`[M`, and whether
  any layer's query defines an object, for the `it`/`at` fallback.

### 2. Extension API

Deliverables:
- `documents.textObjects` and `documents.textObjectStarts` in the protocol,
  host glue and `knot.d.ts`, waiting for a current tree.
- The same calls in the extension test host and facade.

Validation:
- Product API tests: a read right after an edit sees the new tree, a closed
  document is rejected, and a language without a query returns empty.

Review gate: `just check`.

**Implementation context:**
- Handlers mirror the symbols read in `src/app/extensions/host/handlers.rs`
  and `src/app/extensions/host.rs`.
- The protocol type goes in `crates/knot-protocol/src/lib.rs`.
- JS: `crates/knot-host/src/js/knot.ts`, `knot.d.ts` and `bootstrap.ts`.
- Tests mirror `src/app/product/tests/symbols_api.rs`.

**Model:** Sonnet.

### 3. Vim objects and motions

Deliverables:
- `if`/`af`, `ic`/`ac` and `ia`/`aa` in operator-pending and visual mode, with
  counts.
- `]m`/`[m` and `]M`/`[M` over function starts and ends.

Validation:
- Vim package tests over Rust fixtures through the real editor.

Review gate: `just check`; in a Rust file, `daf`, `cia`, `vic` and `3]m`.

**Implementation context:**
- `TextObject` and key parsing in `extensions/@knot/vim/src/keys.ts` (around
  `"paren"`).
- Region building in `vim/src/objects.ts`.
- Visual mode in `vim/src/visual.ts`.
- Motions in `vim/src/motions.ts`.
- The host read goes behind the editor's document, as `Lines` does.

**Model:** Sonnet.

### 4. Queries: C family

Deliverables: `textobjects` queries and cases for C, C++, Java, Go, Kotlin and
Swift.

Validation: the case runner.

Review gate: `just check`.

**Implementation context:** each `extensions/@knot/language-*/src/queries/`
and `test/cases/`, following the Rust query.

**Model:** Sonnet.

### 5. Queries: scripting languages

Deliverables: queries and cases for TypeScript/TSX (functions, classes,
parameters), Python, Ruby, Lua and shell.

Validation: the case runner.

Review gate: `just check`.

**Implementation context:** same as checkpoint 4.

**Model:** Sonnet.

### 6. Tags and markup

Deliverables:
- `@tag.*` queries and cases for HTML, XML and TSX.
- Vim `it`/`at` from the tree where a query exists, keeping the text scan
  elsewhere.
- Queries for CSS, JSON, YAML and TOML where upstream has them.

Validation:
- Case runner.
- Vim tests for nested and self-closing tags, and for a `<script>` injection.

Review gate: `just check`; `dit` and `vat` in an HTML file.

**Implementation context:**
- Queries in the `language-html`, `language-xml` and `language-typescript`
  packages.
- Tags in `vim/src/objects.ts`.

**Model:** Sonnet.

### 7. Native structural selection

Deliverables:
- Expand Selection and Shrink Selection commands with multi-cursor support
  and a shrink stack per editor.
- Default bindings and Vim visual-mode bindings.

Validation:
- Editor-state model tests: expansion across injected layers, shrink after
  expand, and the stack clearing on edits and on other selection changes.

Review gate: `just check`; expand and shrink in a Rust file and in a Markdown
code fence.

**Implementation context:**
- Node walk in `crates/knot-model/src/syntax/`, beside `brackets.rs`, which
  already walks layers by offset.
- Editor state and commands in `crates/knot-model/src/editor/commands.rs`,
  with tests in `editor/tests`.
- Registration follows the existing editor commands in `src/app/editor/`.
- Keymaps in `extensions/@knot/keymaps`, and Vim bindings in `vim`.

**Model:** Opus. Selection-stack lifecycle across edits and multiple cursors.

### 8. Documentation

Deliverables:
- The `textobjects` query and structural selection in
  `docs/architecture/editor-and-languages.md`.
- The decision and its index line.
- Removal of D144 and of this plan.

Validation: `just check`.

Review gate: the docs read against the shipped behavior.

**Implementation context:** `docs/README.md`.

**Model:** Sonnet.
