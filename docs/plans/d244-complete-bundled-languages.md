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
- **Wiring a new language:** besides the seams above, add the grammar to the
  `samples` in `crates/knot-model/src/syntax/grammars.rs`, to `GRAMMARS` in
  `scripts/extensions/testing/host.ts`, to both lists in
  `scripts/extensions/testing/languages.test.ts` (plus a claimed-name case),
  and to `crates/knot-app/tests/bundled_packages.rs`.
- **Fast loop:** `cargo test -p knot-ext-languages` runs the case files and
  highlight fixtures, and `scripts/check-extensions.sh` the TypeScript side.
- **Pitfalls:**
  - File names match case-insensitively, so `Justfile` and `justfile`
    collide in the "no two languages claim the same name" test.
  - Assertion comment lines sit at column 0, so in a fixture for an
    indentation-sensitive language they end an indented body. Put header
    assertions on a bodiless line, and assertions for a body line after the
    whole body.
  - A `#set! priority` needs the extra outer parentheses:
    `((node) @capture (#set! priority 90))`.
  - Queries are `String.raw` templates, so a literal backtick (Go raw
    strings, Kotlin identifiers) must be interpolated, not escaped:
    `` const TICK = "`" `` and `"${TICK}"`.
  - `@spell` isn't a Knot capture; drop it from nvim's queries.
- **Docs:** update the language list in
  `docs/architecture/editor-and-languages.md` if it names the languages.

## Checkpoints

**Implementation context** for checkpoints 2–20 is the shared context above.
Each starts from nvim-treesitter's `queries/<lang>/` for its grammar. The gap
fills extend the existing package's `languages.ts`, `src/queries/`, and
`test/` folders.

### 1. Language setting defaults ✅

A registration's `settings` map supplies lifecycle-owned defaults that rank
below any user entry with at least one fact and above global user values; see
[languages API](../extension-api/languages-and-themes.md#setting-defaults).
The architecture doc is updated in the wrap-up.

### 2. Make ✅

`make` uses `tree-sitter-make` (v1.1.1, 216 KB compiled) and sets
`editor.insertSpaces: false`. The grammar has no indents query: Enter keeps the
recipe's tab. Bash is injected into recipe lines and `$(shell …)` calls.

### 3. Dockerfile ✅

`dockerfile` uses camdencheek's `tree-sitter-dockerfile` (v0.2.0, 109 KB
compiled). Detection matches exact file names and extensions, so `Dockerfile.*`
isn't claimed. The grammar has no natural structure for indents or folds. Bash
is injected per shell fragment, since `injection.combined` isn't supported.

### 4. just ✅

`just` uses IndianBoy42's `tree-sitter-just` (v0.2.0, 94 KB compiled) and claims
`justfile`, `.justfile`, and `*.just`. It has comments, brackets, indents and
folds for recipes, and symbols for recipes, variables, aliases, and modules.
Bash is injected into each recipe text run and backtick command, since
`injection.combined` isn't supported; a recipe with a `bash`, `python`, or
`node` shebang is injected as that language instead.

Review gate: `just check`, then open the repo's `justfile` and check
highlighting, the injected shell, symbols, and Enter inside a recipe.

### 5. INI and `.env` ✅

`ini` uses justinmk's `tree-sitter-ini` (v1.4.0, 17 KB compiled) and claims
`*.ini`, `*.cfg`, `.editorconfig`, `.npmrc`, `setup.cfg`, and `tox.ini`. It
has comments (`;` and `#`), brackets, folds, and symbols for sections. The
grammar has no natural structure for indents: Enter keeps the previous line's
indentation, which is right for a flat section list.

`shellscript` claims `.env` (`.envrc` was already claimed). Suffixed variants
such as `.env.local` aren't claimed: detection matches file names exactly, so
there is no `.env.*` pattern to claim.

Review gate: `just check`, then open `.editorconfig` and a `.env` file.

### 6. Go ✅

Gap fill: comments, brackets (including backquote raw strings), indents,
folds, and `editor.insertSpaces: false`. Symbols already exist.

Review gate: `just check`, then type a function, struct, and `switch` in a new
Go file. Check that indentation uses tabs and that folds and Toggle Comment
work.

### 7. Java ✅

Done: comments, brackets, indents, folds, and a highlight fixture.
Single-line imports don't fold (they form no multi-line region). Case
bodies indent through the switch group, `immediate` so Enter after a bare
label holds the body.

Review gate: `just check`, then type a class with methods and a `switch`.

### 8. Shell script ✅

Done: `#` comments (Toggle Comment works in `.env` too), brackets,
indents for conditionals, loops, cases, functions, and command
substitutions, and folds for the same structures plus heredocs.

### 9. CSS ✅

Done: `/* */` comments, brackets, indents, folds, and symbols for rule
selectors named by their `selectors`. At-rules with a query, such as
`@media`, have no single node naming them, so they contribute no symbol
and the rules they hold list at the top level. A folded rule hides its
closing brace, which belongs to the rule's inner block. The highlight
assertion harness reads `/* */` comments. `just check` passes.

Review gate: `just check`, then edit a stylesheet.

### 10. JSON and JSONC ✅

Done: brackets for both, `//` and `/* */` comments for JSONC only,
indents, folds, and symbols for object keys named by their string. A folded
object or array leaves its closer visible, which is a direct child. A
document that is only a string highlights as one, so quote auto-closing is
suppressed inside it. Both default to two-space indentation. `just check`
passes.

Review gate: `just check`, then edit `tsconfig.json` and a `.json` file.

### 11. YAML ✅

Done: `#` comments, brackets and quotes, indents (a key with no value yet
indents on Enter, `immediate`), folds for mapping pairs and sequence items,
symbols for block mapping keys, and a two-space, spaces-only default. Keys now
outrank the scalar fallback they overlap. `just check` passes.

Review gate: `just check`, then edit a CI workflow file.

### 12. HTML ✅

Done: brackets and quotes, indents, folds for elements, script, style, and
comments, and symbols for elements with an `id`. The `html` element doesn't
indent its children, and HTML defaults to two-space indentation. Enter between
`<div>` and `</div>` puts the caret at the end tag's column. Detecting the
indentation width of other files is D270. `just check` passes.

Review gate: `just check`, then type nested elements and a `<script>` block.

### 13. SQL ✅

Decision: DerekStride stays. The grammar adds 13.5 MB (+15.7%) to the stripped
release binary (99.4 MB against 86.0 MB). Trimming its statement families
only reaches 36 MB of `parser.c` from 47 MB and costs a fork patch. The
polyglot grammar's ANSI base is a 3.1 MB library, but it is young and
unproven. SQL moves to a wasm grammar once D065 lands; the queries carry over.

Done: symbols for the objects each `CREATE` statement makes (tables, views,
indexes, sequences, types, functions, procedures, triggers, schemas,
databases, roles, and extensions). The existing highlights, indents, folds,
and editing data were re-checked and stand.

### 14. XML and DTD ✅

Done: symbols for XML elements, named by tag, self-closing ones included. DTD
gets no indents: its declarations are flat, and a multi-line `ATTLIST` has no
consistent layout.

### 15. C ✅

`c` uses `tree-sitter-c` (v0.24.2, 3.9 MB `parser.c`, 646 KB compiled) and
claims `*.c` and `*.h`.

Done: comments, brackets, indents, folds, and symbols for functions, structs,
enums, typedefs, fields, enum members, and macros. No injections: C embeds no
language Knot ships.

### 16. Swift ✅

Done: `swift` (alex-pinkus/tree-sitter-swift 0.7.4, 23 MB `parser.c`, 4.4 MB
compiled — the only maintained Swift grammar) claiming `*.swift`, with
comments, brackets, indents, folds, and symbols; no injections or setting
defaults. `fallthrough` matches by text since the grammar parses it as an
identifier, and the ternary `?` carries priority 101 over the operator
capture. Folds capture bodies, `case` sits at switch level. Known limit,
shared with every bundled language (probed identical on Go): Enter after a
closer-ended line at end of file lands at column 0; mid-file it indents
correctly.

### 17. Lua ✅

Done: `lua` (MunifTanjim/tree-sitter-lua v0.0.19, 324 KB `parser.c`, 92 KB
compiled) claiming `*.lua` with the `lua` interpreter, with comments,
brackets, indents, folds, and symbols for functions, methods, and functions
assigned to variables and table fields; no injections. `end` lines fold
inclusively while `}` lines stay exclusive, and toggling a comment on a
`--[[ ]]` line strips the shared `--` prefix.

### 18. Ruby ✅

Done: `ruby` (`tree-sitter-ruby` v0.23.1, 15 MB `parser.c`, 2.1 MB
compiled) claiming `*.rb`, `*.gemspec`, `*.rake`, `Gemfile`, and `Rakefile`
with the `ruby` interpreter, with `#` comments, brackets, indents, folds,
and symbols for classes, modules, methods, and top-level functions; no
injections. It defaults to two-space indentation, like JSON.

Queries start from nvim-treesitter's, with `#lua-match?` as
`#match?`/`#not-match?`, `@spell`/`@nospell` dropped, the shebang directive
after the documentation patterns it would otherwise lose to, and the removed
`(setter …)` node dropped. Folds add the loop, `begin`, `block`, and
`else`/`elsif` counterparts; indents add `(string) @indent.auto` and
`(ERROR "def") @indent.begin`. A bare `elsif` outdents only on reindent.

### 19. Kotlin ✅

Done: `kotlin` (fwcd/tree-sitter-kotlin 0.3.8, 23.6 MB `parser.c`, 3.9 MB
compiled — over the ~3 MB flag, but the only grammar nvim-treesitter targets;
the tree-sitter-grammars fork is an incompatible rewrite) claiming `*.kt` and
`*.kts`, with comments, brackets, indents, folds, and symbols for packages,
classes, interfaces, objects, functions, methods, properties, fields, enum
entries, type aliases, and constructors; no injections or setting defaults.

Queries start from nvim-treesitter's, with `#lua-match?` as `#match?`,
`@spell` dropped, the whole string literal first so interpolation paints over
it, and `..<` split into `..` plus `<` with `!is` and `!in` added, matching
the 0.3.8 tokens. `Greeter(name)` paints as a call, since only annotations
produce a constructor node. Symbols list `enum` classes as classes and `catch`
parameters as variables, matching the grammar's shapes. Indents mark
statement-level nodes, never bodies; a bare `->` indents its body through
error recovery.

Review gate: `just check`, then edit a Kotlin file and a `build.gradle.kts`.

### 20. C++ ✅

`cpp` uses `tree-sitter-cpp` (v0.23.4, 17 MB `parser.c`, 3.4 MB compiled —
over the ~3 MB flag, but the tree-sitter organization's grammar that
nvim-treesitter targets, with no alternative) and claims `*.cpp`, `*.cc`,
`*.cxx`, `*.hpp`, `*.hh`, and `*.hxx`. `*.h` stays C.

Done: comments, brackets, indents, folds, and symbols for namespaces,
classes, structs, enums, functions, methods, type aliases, concepts, and
macros; no injections or setting defaults.

Queries start from nvim-treesitter's, with the C queries as the base they
inherit, `#lua-match?` as `#match?`, `@spell` dropped, and the
`#has-parent?`/`#has-ancestor?` patterns rewritten: qualified names spell out
each nesting depth, and the method-name pattern matches `field_identifier`
declarators directly. Later patterns win on nodes both paint, so uppercase
`std::vector` scopes read as types, `x.foo()` calls as methods, and
`Base(1)` initializers as constructors. An in-class constructor declaration
paints as a function, since the base paints every `identifier` declarator
that way. Indents add the condition clause, the member-initializer list
(`start_at_same_line`, so the `:` line indents), and the access-specifier
branch. Folds add the range loop, class, template, namespace, try/catch, and
lambda nodes. Symbols split functions from methods by parent: free functions
under the translation unit, a namespace or linkage body, or a template
header, and methods inside a class body; concepts list as interfaces, Rust's
trait precedent, and in-class operators as methods.

Review gate: `just check`, then edit a C++ file with a class, namespace, and
template.

### 21. Wrap-up

Move what lasts into the docs:

- language setting defaults in `docs/architecture/editor-and-languages.md`;
- the grammar choices and the SQL outcome in `docs/decisions/semantic-ui.md`
  and its index entry.

Then delete this plan and the roadmap item.

Review gate: `just check`, then read the doc changes.
