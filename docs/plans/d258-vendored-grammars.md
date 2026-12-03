# D258 — Vendored tree-sitter grammars

Source: [roadmap D258](../roadmap.md). Context: [syntax highlighting
decision](../decisions/semantic-ui.md#syntax-highlighting), [editor and
languages](../architecture/editor-and-languages.md).

## Outcome

Knot compiles every grammar from generated C sources checked into the repo,
with no `tree-sitter-*` grammar crates. The build no longer depends on what
`cc` version a grammar crate pins, every grammar is at its latest upstream
release, and SQL files open with syntax highlighting and editing support.

## Design

- **`crates/knot-grammars`** is a new leaf crate that only compiles C. It holds
  `grammars/<id>/` with the upstream `parser.c`, optional `scanner.c`,
  `tree_sitter/*.h`, and `LICENSE`. Its `build.rs` compiles every grammar with
  `cc` (feature `parallel`, so one crate doesn't compile serially), and
  `src/lib.rs` exposes one `tree_sitter_language::LanguageFn` per grammar. It
  depends only on `tree-sitter-language`.
- **`knot-model`** keeps the grammar-ID table in `syntax/grammars.rs`, now
  pointing at `knot-grammars`; IDs don't change.
- **`grammars/sources.toml`** records each grammar's repository, release tag,
  and source subdirectory (for multi-grammar repos such as TypeScript, XML, and
  Markdown).
- **`just vendor-grammar <id>`** reads the manifest entry, fetches that tag,
  and replaces `grammars/<id>/` with its generated sources and license. When a
  repository doesn't commit `parser.c` at the tag, the recipe runs
  `tree-sitter generate` there (needs the tree-sitter CLI). Updating a grammar
  means editing its tag and rerunning the recipe.
- `.gitattributes` marks `crates/knot-grammars/grammars/**` as
  `linguist-generated`. The C (about 51 MB today) is committed as plain files.
- Every grammar moves to its latest upstream release in the same step; any
  bundled query or editing case the update breaks is fixed alongside.

## Exclusions

- Runtime grammar loading stays D065.
- Grammars for D243 and D244 are added by those items, using this crate and
  recipe.
- No automatic update check for grammar releases.

## Checkpoints

### 1. Grammar crate with Rust ✅

Rust was already at its latest release (v0.24.2), so no query changes were needed.

Deliverables:

- `crates/knot-grammars` with build script, bindings, and manifest, holding
  the Rust grammar (parser and scanner) at its latest release.
- `just vendor-grammar` recipe and `.gitattributes` entry.
- `knot-model` takes `rust` from `knot-grammars`; `tree-sitter-rust` leaves
  the workspace. The other grammars still come from their crates.
- Rust queries, editing data, and test cases adjusted to the updated grammar.
- Docs: the system map in `architecture.md` and
  `architecture/editor-and-languages.md` name `knot-grammars`;
  `docs/development.md` documents `just vendor-grammar`.

Validation: `grammars.rs` tests (sorted IDs, fake host list, every grammar
loads and parses), the Rust cases in the bundled language suite, and
`just check`.

Review gate: rerun `just vendor-grammar rust` and confirm a clean diff; open a
Rust file in `just run` and check highlighting, folding, and indentation.

Implementation context:

- Mirror the upstream bindings' `build.rs` (e.g.
  `~/.cargo/registry/src/*/tree-sitter-rust-*/bindings/rust/build.rs`) for
  include paths and flags (`-std=c11`, unused-parameter warnings off), and
  their `lib.rs` for the `extern "C"` declaration and `LanguageFn::from_raw`.
- Add the crate to the workspace members; grammar C should build optimized in
  dev like `[profile.dev.package.tree-sitter]` in the root `Cargo.toml`.
- `crates/knot-model/src/syntax/grammars.rs` keeps its `GRAMMARS` table and
  tests; only the constructors change.
- Query breakage shows up in `crates/knot-ext-languages/tests/languages/`
  (`highlights.rs`, `folds.rs`, `indents.rs`, `brackets.rs`, `editing.rs`)
  over the packages in `extensions/@knot/language-*`; queries live in each
  package's `src/queries/`.
- Add the recipe to `justfile` next to `libghostty-bindings`, with its logic in
  a script under `scripts/` like `scripts/libghostty-bindings.sh`.

### 2. Remaining grammars

Deliverables:

- The other 13 grammars vendored at their latest releases: bash, css, go,
  html, java, javascript, json, markdown and markdown_inline, python, toml,
  typescript and tsx, xml and dtd, yaml. Multi-grammar repositories use the
  manifest's source subdirectory.
- Every `tree-sitter-*` grammar crate leaves the workspace `Cargo.toml` and
  `Cargo.lock`.
- Bundled queries, editing data, and test cases adjusted to the updated
  grammars.
- Docs: the syntax decision in `decisions/semantic-ui.md` says grammars are
  vendored and drops the SQL note.

Validation: `grammars.rs` tests, the bundled language case suite, and
`just check`.

Review gate: `cargo tree -i cc` shows only the workspace's own `cc` use; open
a TypeScript, Markdown, and HTML file in `just run` and check highlighting,
folding, and indentation.

Implementation context:

- Same seams as checkpoint 1; `tree-sitter-typescript`, `tree-sitter-xml`,
  and `tree-sitter-md` each build two grammars from subdirectories, so check
  their bindings' `build.rs` for the per-grammar include paths.

### 3. SQL language

Deliverables:

- `sql` grammar vendored from `DerekStride/tree-sitter-sql` at its latest
  release (generated by the recipe if the tag lacks `parser.c`).
- `@knot/language-sql` package registering `sql` (`.sql`) with
  nvim-treesitter highlight and fold queries adapted to Knot's capture names,
  plus comment tokens, bracket pairs, and indent queries.
- Test cases for highlights, folds, comments, brackets, and indents.

Validation: `grammars.rs` sample for `sql`, the package's `test/` cases, the
bundled language case suite, and `just check`.

Review gate: open a `.sql` file in `just run`; check highlighting, comment
toggling, folding, and indentation.

Implementation context:

- Mirror `extensions/@knot/language-toml` (`knot.jsonc`, `src/languages.ts`,
  `src/queries/`, `test/cases/`).
- Register the package in `crates/knot-ext-languages/build.rs`,
  `crates/knot-app/tests/bundled_packages.rs`, and
  `scripts/extensions/testing/languages.test.ts`; add `sql` to the fake host's
  `GRAMMARS` in `scripts/extensions/testing/host.ts`.
