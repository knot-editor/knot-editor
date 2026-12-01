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

Complete: the packages, grammar crates and grammar IDs are gone, and the docs
no longer name them.

### 2. Wider file claims ✅

Complete: the claim lists in the Design section are in the packages, and
`scripts/extensions/testing/languages.test.ts` checks that each kind of claim
resolves to its language.

### 3. XML and DTD (pending review gate)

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

Implemented: the package, grammars, queries, editing data, and cases are in.
Folding an element hides its end tag too, since a fold stays visible only on a
closing bracket. Enter between `<a>` and `</a>` on one line is the native
tag-splitting behavior (D131), so the indent cases cover Enter after a start
tag. The personal-config `post-init.js` has `Try: Open XML Sample` and
`Try: Open DTD Sample`.

Review gate: try highlighting, folding, Enter indentation, comment toggling,
and quotes in the real app.

## Deferred decisions

- Whether DTD gets indents once its folds are in use.
