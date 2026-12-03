# D244 — Complete bundled languages

Source: [roadmap D244](../roadmap.md), which also absorbs D132's editing data.
Related: [editor and languages](../architecture/editor-and-languages.md),
[languages API](../extension-api/languages-and-themes.md),
[syntax highlighting decision](../decisions/semantic-ui.md#syntax-highlighting).

## Outcome

Every bundled language works fully, not just its highlighting:

- New languages:
  - Make, Dockerfile, just, and INI.
  - `.env` and `.envrc` open as shell script.
  - C, C++, Lua, Ruby, Kotlin, and Swift.
- Existing languages fill their gaps: Go, Java, shell script, CSS, JSON and
  JSONC, YAML, HTML, SQL, and XML and DTD.
- A Makefile or Go file indents with tabs by default, because a language can
  supply setting defaults.
- The SQL grammar's binary cost is measured and settled.

## The bar for a complete language

A language counts as complete when it has:

- highlights;
- `comments` and `brackets` editing data;
- injections where the language embeds another one Knot ships;
- indents, folds, and symbols wherever there is a natural structure to use.
  nvim-treesitter's queries for the grammar are the starting point, adapted
  to Knot's captures.

Skip a query only when it means nothing for that language, such as symbols
for CSS selectors in a plain stylesheet, or indents for Make. Say so in the
checkpoint.

A language without a folds query folds by indentation, and one without an
indents query keeps the previous line's indentation. Use that fallback only
where it is already right, such as YAML folds.

Each language gets the package tests Rust has:

- `test/cases/{comments,brackets,indents,folds,symbols}.jsonc` for the queries
  it has;
- a highlight fixture in `test/fixtures/` with assertions, run by
  `crates/knot-ext-languages/tests/languages/`.

## Design

### Language setting defaults

`LanguageDefinition` gains an optional `settings` map, for example
`{ "editor.insertSpaces": false }`. These values are defaults the registering
lifecycle owns. Unregistering or teardown removes them. They aren't user
values.

Resolution in `SettingsStore::find` ranks entries by fact count, then by
sequence. A language default acts like an entry scoped to `{ language }`,
but it loses to any user entry with the same fact count. The resulting order:

1. a document value
2. a user value for that language
3. the language default
4. a global user value
5. the definition's default

So Make and Go get tabs even when the global setting is spaces, which matches
VS Code. Content-based indentation detection still writes document values,
so it still wins.

Keys must be defined settings whose values pass validation. An invalid
default rejects the registration.

### Grammars

Each new grammar is vendored with `just vendor-grammar <id>` from an entry in
`crates/knot-grammars/grammars/sources.toml`. The script generates `parser.c`
when a tag doesn't commit it, which Swift needs.

Pick the grammar source per language, preferring the `tree-sitter` or
`tree-sitter-grammars` organizations, and record the compiled static-library
size in the checkpoint. Flag any grammar above about 3 MB compiled to the user
before committing to it.

### SQL size

The DerekStride grammar generates a 47 MB `parser.c` and a 13.5 MB static
library, more than all the other grammars combined. The SQL checkpoint:

- measures how much the shipped release binary grows with it, stripped,
  against a build without it;
- compares it with alternative grammars on size, dialect coverage, and
  maintenance;
- brings the decision to the review gate before filling SQL's gaps against
  whichever grammar stays.

## Exclusions

- Git languages and `knot --wait` (D243).
- Syntax-scoped editing configuration such as JSX comments (D130).
- Richer editing data beyond comments and brackets (D131).
- Language servers and semantic tokens (D067).
- Runtime grammar loading (D065). Every language here is bundled.
- Injections of languages Knot doesn't ship, such as regex, JSDoc, and
  GraphQL.

## Deferred decisions

- The grammar source for each new language, chosen in its checkpoint.
- The SQL grammar, chosen at that checkpoint's review gate.

## Shared implementation context

These are the seams every language checkpoint touches:

- **Grammar:** add the entry in `crates/knot-grammars/grammars/sources.toml`
  and run `just vendor-grammar <id>`. Then add a `grammar!` entry in
  `crates/knot-grammars/src/lib.rs` and a sorted `GRAMMARS` entry in
  `crates/knot-model/src/syntax/grammars.rs`.
- **Package:** use `extensions/@knot/language-<name>/`, with `knot.jsonc`,
  `src/{extension,main,languages}.ts`, and `src/queries/*.ts`. Mirror
  `language-rust`, the complete reference, for both queries and tests. A new
  package is added to `crates/knot-ext-languages/build.rs`.
- **Registration:** in `languages.ts`, set `fileExtensions`, `fileNames`, and
  `interpreters`, plus `FILE_ICONS` with a Lucide glyph and a color.
- **Highlight assertions:** the `COMMENTS` list in
  `crates/knot-ext-languages/tests/languages/highlights.rs` holds the comment
  prefixes fixtures can use. Extend it when a language comments otherwise,
  such as Lua's `--` (already present) or `;` for INI.
- **Markdown fences:** `extensions/@knot/language-markdown/src/queries/injections.ts`
  maps info strings to language IDs. Check that each new language's common
  fence names resolve.
- **Docs:** update the language list in
  `docs/architecture/editor-and-languages.md` if it names the languages.

## Checkpoints

**Implementation context** for checkpoints 2–20 is the shared context above.
Each starts from nvim-treesitter's `queries/<lang>/` for its grammar. The gap
fills extend the existing package's `languages.ts`, `src/queries/`, and
`test/` folders.

### 1. Language setting defaults (built; review gate pending)

Deliverables:

- An optional `settings` field on language registrations, applied as
  lifecycle-owned defaults with the precedence above.
- The extension API type and the languages API doc.

Validation:

- Model tests for the precedence order, removal on unregister and teardown,
  and rejection of undefined keys and invalid values.
- A package test showing a registered default resolving for a document of
  that language.

Review gate: `just check`. Then, in personal config, register a language with
`settings: { "editor.insertSpaces": false }` and confirm Enter indents with a
tab in a file of that language.

**Implementation context:**

- `crates/knot-model/src/languages.rs`: `LanguageDefinition`, and how the
  registry stores definitions per lifecycle.
- `crates/knot-model/src/settings.rs`: `SettingsStore::find` and `get`, plus a
  defaults layer keyed by language and lifecycle, mirroring how
  `remove_lifecycle` drops definitions.
- The registration handler in `src/app/languages.rs` and
  `src/app/extensions/host/handlers.rs`, which validates through the store and
  removes the layer on unregister and teardown.
- `DocumentInfo.indentation` must recompare when defaults change, as it does
  for writes (`docs/architecture/extension-host.md#settings`).
- The TS type lives where `LanguageDefinition` is declared under
  `extensions/lib`.

### 2. Make

The `make` language claims `Makefile`, `makefile`, `GNUmakefile`, and `*.mk`,
and sets `editor.insertSpaces: false`. It gets comments, brackets, folds where
the grammar has rule and conditional nodes, and symbols for targets and
variables. Bash is injected into recipes if the grammar exposes shell text.
Use `tree-sitter-make`.

Review gate: `just check`, then open a sample Makefile. Check highlighting,
Toggle Comment, that Enter in a recipe inserts a tab, and the symbols picker.

### 3. Dockerfile

The `dockerfile` language claims `Dockerfile`, `Containerfile`,
`*.dockerfile`, and `Dockerfile.*`. It gets comments, brackets, symbols for
stages (`FROM … AS name`), and bash injected into `RUN` shell form. Choose the
grammar source (the old crate's bindings are stale, so vendor the generated
sources).

Review gate: `just check`, then open a sample Dockerfile and check
highlighting, the injected shell, and symbols.

### 4. just

The `just` language claims `justfile`, `.justfile`, and `*.just`. It gets
comments, brackets, indents for recipe bodies, folds, and symbols for recipes
and variables, plus bash injected into recipe lines. Choose the grammar source
as for Dockerfile.

Review gate: `just check`, then open the repo's `justfile` and check
highlighting, the injected shell, symbols, and Enter inside a recipe.

### 5. INI and `.env`

- `ini` claims `*.ini`, `.editorconfig`, `.npmrc`, `setup.cfg`, `tox.ini`, and
  `*.cfg`. It gets comments (`;` and `#`), brackets, folds and symbols for
  sections.
- `shellscript` claims `.env`, `.env.*`, and `.envrc`.

Review gate: `just check`, then open `.editorconfig` and a `.env` file.

### 6. Go

Gap fill: comments, brackets (including backquote raw strings), indents,
folds, and `editor.insertSpaces: false`. Symbols already exist.

Review gate: `just check`, then type a function, struct, and `switch` in a new
Go file. Check that indentation uses tabs and that folds and Toggle Comment
work.

### 7. Java

Gap fill: comments, brackets, indents, and folds.

Review gate: `just check`, then type a class with methods and a `switch`.

### 8. Shell script

Gap fill: comments, brackets, indents (`if`, `case`, functions, loops), and
folds.

Review gate: `just check`, then type an `if` and a `case` block in a new
script.

### 9. CSS

Gap fill: comments, brackets, indents, folds, and symbols for rule selectors
and `@media` blocks if they read well in the picker.

Review gate: `just check`, then edit a stylesheet.

### 10. JSON and JSONC

Gap fill: brackets for both, `//` and `/* */` comments for JSONC only,
indents, folds, and symbols for object keys.

Review gate: `just check`, then edit `tsconfig.json` and a `.json` file.

### 11. YAML

Gap fill: comments, brackets, indents, and symbols for mapping keys. Folds use
the indentation fallback unless the grammar's nodes fold better.

Review gate: `just check`, then edit a CI workflow file.

### 12. HTML

Gap fill: brackets, indents, folds, and symbols for elements with an `id`.
Check that the existing CSS and JavaScript injections still highlight.

Review gate: `just check`, then type nested elements and a `<script>` block.

### 13. SQL

First the size decision, as described under [SQL size](#sql-size), brought
to the review gate. Then, against the chosen grammar, the gap fill: symbols
for `CREATE` statements, and re-checking the existing highlights, indents,
folds, and editing data.

Review gate: report the size numbers and the recommendation. After that is
agreed, `just check` and edit a schema file.

### 14. XML and DTD

Gap fill: symbols for XML elements, and indents for DTD if its structure
warrants them.

Review gate: `just check`, then edit an XML file.

### 15. C

New language `c` claiming `*.c` and `*.h`. Full bar, with symbols for
functions, structs, enums, typedefs, and macros. Use `tree-sitter-c`.

Review gate: `just check`, then edit a C file.

### 16. C++

New language `cpp` claiming `*.cpp`, `*.cc`, `*.cxx`, `*.hpp`, `*.hh`, and
`*.hxx`. Full bar. `*.h` stays C. Use `tree-sitter-cpp` and record its size.

Review gate: `just check`, then edit a C++ file with a class, namespace, and
template.

### 17. Lua

New language `lua` claiming `*.lua` with interpreter `lua`. Full bar.

Review gate: `just check`, then edit a Lua file.

### 18. Ruby

New language `ruby` claiming `*.rb`, `Gemfile`, `Rakefile`, `*.gemspec`, and
`*.rake`, with interpreter `ruby`. Full bar.

Review gate: `just check`, then edit a Ruby class.

### 19. Kotlin

New language `kotlin` claiming `*.kt` and `*.kts`. Full bar. Record the
grammar size, and flag it before continuing if it's large.

Review gate: `just check`, then edit a Kotlin file and a `build.gradle.kts`.

### 20. Swift

New language `swift` claiming `*.swift`. Full bar. The grammar's tag doesn't
commit `parser.c`, so vendoring generates it. Record the size.

Review gate: `just check`, then edit a Swift file.

### 21. Wrap-up

Move what lasts into the docs:

- language setting defaults in `docs/architecture/editor-and-languages.md`;
- the grammar choices and the SQL outcome in `docs/decisions/semantic-ui.md`
  and its index entry.

Then delete this plan and the roadmap item.

Review gate: `just check`, then read the doc changes.
