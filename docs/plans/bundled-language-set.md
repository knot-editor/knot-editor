# Bundled language set: XML, claims, and removals

Related: [syntax highlighting](../decisions/semantic-ui.md#syntax-highlighting),
[language editing configuration](../decisions/editing.md#language-editing-configuration),
[languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages),
roadmap [D132](../roadmap.md), [D131](../roadmap.md), [D065](../roadmap.md).

## Outcome

- XML files open highlighted, with element folding, tag-based indentation,
  `<!-- -->` comment toggling, and quote auto-closing. DTD files highlight too.
- Common files that opened as plain text are detected: more JSON, JSONC,
  shell, YAML, TOML, Python, and Markdown file names and extensions.
- C, C++, and Tree-sitter Query are no longer bundled. Their grammars leave the
  binary; C and C++ return as a third-party example package once runtime
  grammars exist (D065).

## Design

- **One package for XML and DTD.** `@knot/language-xml` registers `xml` and
  `dtd`, one query family from one upstream grammar (`tree-sitter-xml`, from
  tree-sitter-grammars, which exposes `LANGUAGE_XML` and `LANGUAGE_DTD`). It
  doesn't join `@knot/language-html`: the grammars and queries differ.
  - `xml` claims `xml xsd xsl xslt svg plist rss atom xaml wsdl resx csproj
    fsproj vbproj props targets iml`. `xhtml` stays HTML. Detection works on
    names, extensions, and shebangs only, so a `<?xml` first line isn't used.
  - `dtd` claims `dtd`.
  - Queries are adapted from nvim-treesitter: highlights, folds, and indents
    for XML; highlights and folds for DTD.
  - Editing data for both: block comment `<!-- -->`; `"` and `'` auto-close
    outside strings and comments; `<`/`>` match but don't auto-close
    (`autoClose: false`), since `<` is typed in text and before names that
    would make an inserted `>` a nuisance.
- **Claims are plain list additions** in each package's `fileExtensions`,
  `fileNames`, and `interpreters`. Detection matches the base name, so path
  claims like `.vscode/settings.json` stay out. The additions:
  - JSON: `geojson`; `composer.lock`, `flake.lock`, `.watchmanconfig`.
  - JSONC: `code-workspace`; `.eslintrc`, `.jshintrc`, `.swcrc`,
    `.devcontainer.json`, `tsconfig.base.json`.
  - Shell: `.zlogin`, `.zlogout`, `.bash_logout`, `.envrc`, `.xinitrc`,
    `PKGBUILD`, `APKBUILD`.
  - YAML: `.clang-format`, `.clang-tidy`, `.clangd`, `.yamllint`.
  - TOML: `poetry.lock`, `uv.lock`, `rust-toolchain`.
  - Python: interpreters `pypy`, `pypy3`, `uv` (`#!/usr/bin/env -S uv run`).
  - Markdown: `mdown`, `mkdn`.
  Each list is final at the checkpoint's review; candidates whose grammar
  doesn't parse them (JSON5, MDX, `.env`) stay out.
- **Removals take everything with them:** packages, grammar crates, grammar
  IDs, the fake host's list, bundled-package lists, and docs naming them.

## Exclusions

- Inserting the closing tag after `>`, and renaming the matching tag. This is
  native editing behavior, not language data; it is noted under D131, where it
  also serves HTML.
- Schema validation, formatting, and XML-specific commands.
- Make, Dockerfile, and justfile (D244), and the git languages with
  `knot --wait` (D243).
- Editing data, folds, and indents for the other highlight-only packages
  (D132).

## Checkpoints

### 1. Drop C, C++, and Tree-sitter Query ✅

Deliverables: the two packages and their grammars are gone, and nothing names
them.

**Implementation context:**
- Delete `extensions/@knot/language-c` and
  `extensions/@knot/language-tree-sitter-query`.
- Remove `tree-sitter-c`, `tree-sitter-cpp`, and `tree-sitter-tsquery` from the
  root `Cargo.toml` workspace dependencies and `crates/knot-model/Cargo.toml`.
- `crates/knot-model/src/syntax/grammars.rs`: drop the `c`, `cpp`, and `query`
  entries and their samples in `every_grammar_loads_and_parses`.
- `scripts/extensions/testing/host.ts`: drop them from `GRAMMARS`
  (`fake_host_lists_every_grammar` checks the match).
- `crates/knot-ext-languages/build.rs` and
  `crates/knot-app/tests/bundled_packages.rs`: drop the package names.
- Docs: `README.md` language list; the package paragraph of
  [syntax highlighting](../decisions/semantic-ui.md#syntax-highlighting) (C++
  building on C's highlights; keep the measurement); D132's language list.

Validation: `just check`.

Review gate: confirm the removal is complete before adding anything.

### 2. Wider file claims

Deliverables: the claim additions above, each detected.

**Implementation context:**
- Edit `src/languages.ts` in `@knot/language-json`, `-shellscript`, `-yaml`,
  `-toml`, `-python`, and `-markdown`.
- The packages' `test/languages.test.ts` (`testLanguagePackage` from
  `knot/testing/languages`) already checks registrations; add detection
  assertions where the helper allows, otherwise a case per new claim kind
  (extension, file name, interpreter) in an existing detection test.

Validation: package tests, `just check`.

Review gate: review the final lists.

### 3. XML and DTD

Deliverables: `@knot/language-xml` with both languages, icons, queries,
editing data, and tests.

**Implementation context:**
- Add `tree-sitter-xml` to the workspace and `knot-model` dependencies; add
  `xml` and `dtd` to `GRAMMARS` in `grammars.rs` (sorted) with samples, and to
  `GRAMMARS` in `scripts/extensions/testing/host.ts`. If the crate doesn't link
  against our `tree-sitter`, stop and discuss rather than vendoring.
- Mirror `@knot/language-toml` for the package layout: `knot.jsonc`,
  `tsconfig.json`, `src/main.ts`, `src/extension.ts`, `src/languages.ts`
  (`LANGUAGES`, `FILE_ICONS`), `src/queries/*.ts` with the nvim-treesitter
  attribution header, and add `language-xml` to
  `crates/knot-ext-languages/build.rs` and
  `crates/knot-app/tests/bundled_packages.rs`.
- Tests mirror TOML's: `test/languages.test.ts`; `test/cases/comments.jsonc`,
  `brackets.jsonc`, `folds.jsonc`, `indents.jsonc` (run by
  `crates/knot-ext-languages/tests/languages`); highlight fixtures in
  `test/fixtures` (`highlights.rs` reads `<!--` assertions).
- Write a `post-init.js` with `try.*` commands opening sample XML and DTD
  buffers.

Validation: package tests, `cargo test -p knot-ext-languages`, `just check`.

Review gate: try highlighting, folding, Enter indentation, comment toggling,
and quotes in the real app.

## Deferred decisions

- Whether DTD gets indents once its folds are in use.
