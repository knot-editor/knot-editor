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

### 1. Model: query and evaluator ✅

Done: `syntax/textobjects.rs` evaluates every layer's `textobjects` query,
`buffer/textobjects.rs` caches it, and the Rust query's cases run through
`crates/knot-ext-languages/tests/languages/textobjects.rs`. Decisions:
- Nodes a match captures under one name span from the first to the last,
  replacing nvim's `#make-range!`.
- A match without an inner capture, such as an empty body or a comment, has
  no inner range (`inner` is optional), rather than reusing the outer one.
- The model also answers the nearest outer ends, for `]M`/`[M`, and whether
  any layer's query defines an object, for the `it`/`at` fallback.
- An empty range at a match's end is outside it.

### 2. Extension API ✅

Done: `documents.textObjects` and `documents.textObjectNeighbors` (starts and
ends, for `]m`/`[m`/`]M`/`[M`) wait for a current tree, and both report
`defined` so `it`/`at` can fall back for a language without a query. The test
host seeds objects with `setTextObjects`. Documented in
[application API](../extension-api/application.md); covered by
`src/app/product/tests/textobjects_api.rs`.

### 3. Vim objects and motions ✅

Done: `extensions/@knot/vim/src/syntax.ts` reads the objects behind the
editor's document, `objects.ts` holds the policy (count-th enclosing match, else
the next match on the line, `i` fails on a match without contents), and
`]m`/`[m`/`]M`/`[M` move over function starts and ends. Visual `if`/`ic`/`ia`
grow an extended selection to the next enclosing match. Cases run in
`test/cases/objects.jsonc` and `motions.jsonc` over a Rust fixture query in
`crates/knot-ext-vim/tests/vim/vim.rs`.

### 4. Queries: C family ✅

Done: `textobjects` queries and cases for C, C++, Java, Go, Kotlin and Swift
in each `language-*` package, run by the same case runner as Rust. Go and
Swift take a body's inner range from the statements inside the list node,
which runs through the final newline.

### 5. Queries: scripting languages ✅

Done: `textobjects` queries and cases for TypeScript/TSX/JavaScript, Python,
Ruby, Lua and shell, run by the same case runner. Shell has function and
comment objects only. In TypeScript a trailing `;` or `,` stays outside the
node, so it is outside the inner range too.

### 6. Tags and markup 🚧

Deliverables:
- `@tag.*` queries and cases for HTML, XML and TSX.
- Vim `it`/`at` from the tree where a query exists, keeping the text scan
  elsewhere.
- Queries for CSS, JSON, YAML and TOML where upstream has them.

Validation:
- Case runner.
- Vim tests for nested and self-closing tags, and for a `<script>` injection.

Done: `tag` queries and cases for HTML, XML and JSX (JavaScript, TSX), and
`comment` or `parameter` queries for CSS, JSON, YAML and TOML. Decisions:
- A tag's inner range runs from its first child to its last, since a query
  cannot start it at the start tag's end; for `<script>` and `<style>` it is
  the raw text, whitespace included.
- Vim had no `it`/`at` before, so the text fallback is new: it pairs tags in
  the text, skipping self-closing and unclosed ones.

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
