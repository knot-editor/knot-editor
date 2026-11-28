# D129 — Split the remaining bundled language packages

Source: [roadmap D129](../roadmap.md#architecture-and-technical-debt).
Related: [languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages),
[language packages decision](../decisions/semantic-ui.md),
[bundled packages](../decisions/extension-host.md#bundled-extension-packages).

## Outcome

`@knot/language-others` is gone. Every bundled language belongs to a package
named for it, so the extension report lists each one, and a user can disable or
replace one language without losing the others. Highlighting, detection, icons,
and injections behave exactly as before.

## Design

- **Package IDs stay flat `@scope/name`.** A nested form such as
  `@knot/language/rust` would touch ID validation
  (`crates/knot-model/src/extensions/package.rs`), the two-level discovery
  walk, storage paths (`src/app/extensions/storage.rs`), the build table, and
  the installed-identity model of the [package manager](package-manager.md),
  only to change how names look. npm, VS Code, and Zed use flat names, and the
  `language-` prefix already groups bundled languages when sorted.
- **One package per query family.** Packages cannot import each other, so
  languages that compose one query set share a package, as TypeScript and
  JavaScript do:

  | Package | Languages |
  |---|---|
  | `@knot/language-c` | C, C++ (C++ highlights build on C's) |
  | `@knot/language-css` | CSS |
  | `@knot/language-go` | Go |
  | `@knot/language-html` | HTML |
  | `@knot/language-java` | Java |
  | `@knot/language-json` | JSON, JSONC (one grammar and query) |
  | `@knot/language-shellscript` | Shell Script |
  | `@knot/language-tree-sitter-query` | Tree-sitter Query (language ID `query`) |
  | `@knot/language-yaml` | YAML |

  Packages are named after their primary language ID, except Tree-sitter
  Query, where `query` alone would not say what the package is. One package per
  language ID was rejected because C++ and JSONC would copy their family's
  queries. The nine isolates cost about 10 MiB resident and about 0.75 ms of
  bootstrap each at startup (the D137 measurement), accepted for per-language
  disabling and an obvious home for each language's editing data.
- Each language's injection queries (HTML's style and script blocks, C++'s)
  move with it; injections name languages by ID, so they work across packages.
  Icons and icon colors move with their language.

## Exclusions

- No behavior change and no new editing data: comment and bracket data for
  these languages is [D132](../roadmap.md), which follows this plan. HTML keeps
  its existing block comment.
- No change to package identity rules, discovery, or storage.

## Checkpoint 1 — Split `@knot/language-others` ✅ (review gate pending)

Done: the nine packages ship, `@knot/language-others` is gone, and the choices
are recorded in [the language packages decision](../decisions/semantic-ui.md#syntax-highlighting).
Each new package measures 1.2 MiB of V8 heap (0.9 MiB for Tree-sitter Query)
under `measure_bundled_package_memory`. Removing D129 from the roadmap and this
plan waits for the review gate.

Deliverables:

- The nine packages above under `extensions/@knot/`, each with `knot.jsonc`,
  `tsconfig.json`, `src/main.ts`, `src/extension.ts`, `src/languages.ts`
  (`LANGUAGES` and `FILE_ICONS`), its `src/queries/` modules, and a
  `test/languages.test.ts` running `testLanguagePackage`. `sample.sh` moves to
  `@knot/language-shellscript/test/fixtures/`.
- `@knot/language-others` deleted.
- The flat-ID choice and the query-family split recorded in the language
  packages entry of `docs/decisions/semantic-ui.md`; the D132 description in
  the roadmap names the new packages instead of `@knot/language-others`; D129
  removed from the roadmap and this plan deleted.

Validation:

- Each package's `node:test` suite and the cross-package
  `scripts/extensions/testing/languages.test.ts` set check (no duplicate IDs,
  extensions, or file names across packages).
- `crates/knot-app/tests/bundled_packages.rs` lists every new package as
  loaded, and its every-grammar-has-a-language check still passes.
- `crates/knot-ext-languages` highlight fixture tests still highlight
  `sample.sh` from its new package.
- `just check`.

Review gate: the extension report lists the nine packages, and C++, HTML with
inline CSS and script, JSONC, and a shell script still highlight in the app.

**Implementation context:**

- Mirror `extensions/@knot/language-python` for the package layout; copy
  `extension.ts` and `main.ts` from `language-others` unchanged. Split
  `src/queries/injections.ts` into the C and HTML packages.
- Register the packages in `crates/knot-ext-languages/build.rs`, the name list
  in `crates/knot-app/tests/bundled_packages.rs`, and the imports of
  `scripts/extensions/testing/languages.test.ts`.
- `crates/knot-ext-languages/tests/languages/highlights.rs` discovers
  `test/fixtures` per package, so it needs no change.
- Package manifests keep the existing license line; query modules keep their
  nvim-treesitter attribution comments.
