# D090 — EditorConfig support

Status: 🚧 approved, not started. Roadmap item [D090](../roadmap.md).

## Goal

A document under folders with `.editorconfig` files gets their indentation,
trailing-whitespace, and final-newline values, the nearest file winning, and
picks up edits to those files without reopening.

## Design

- **Owner.** `@knot/project-settings` reads `.editorconfig` beside
  `.knot/settings.json` in every folder it already walks and watches. No
  native change and no trust check: the file is declarative.
- **Properties.**
  - `indent_style` → `editor.insertSpaces`.
  - `indent_size` / `tab_width` → `editor.tabSize`: `tab_width` when the
    style is `tab`, otherwise `indent_size`; `indent_size = tab` takes
    `tab_width`.
  - `trim_trailing_whitespace` → `files.trimTrailingWhitespace` (`true` →
    `all`, `false` → `off`).
  - `insert_final_newline` → `files.insertFinalNewline`.
  - Any indentation property also writes `editor.detectIndentation: false` in
    the same scope, so EditorConfig beats load-time detection in either
    order: written later, its path value wins the tie with the detected
    document value; written earlier, detection does not run.
- **Sections become `path` globs.** A section without `/` matches at any
  depth (`<folder>/**/<glob>`), one with `/` is relative to the folder.
  `*`, `**`, `?`, `[…]`, `[!…]`, and `{a,b}` carry over to globset. A section
  with a numeric range `{1..3}` is skipped with a notice.
- **Order.** Folders are written root-down as today. In one folder the
  `.editorconfig` is written before `.knot/settings.json`, so Knot's own file
  wins; inside one `.editorconfig`, sections are written in file order, so
  later sections win as the spec says.
- **Problems** (unknown values, bad globs) raise the existing notice; the
  file's other values still apply. Unknown properties are ignored silently,
  as the spec asks.

## Exclusions

- `end_of_line` (D149), `charset` (D009), and a separate indent width (D157):
  Knot has no setting yet; those roadmap items carry the mapping.
- `max_line_length`.
- `unset`: ignored, since honoring it needs a "reset below this folder" write.
- `root = true`: ignored. Farther files still apply to properties the nearer
  file leaves unset; excluding them would need negative path scopes.

## Checkpoints

### 1. 🚧 Parse `.editorconfig` into scoped writes

Deliverables: a pure module turning a folder and a `.editorconfig` text into
an ordered list of `{ key, value, scope }` writes plus problems: the INI
parser (comments, sections, case-insensitive keys and values), the glob
translation, and the property mapping above.

Validation: unit tests for each property, `indent_size = tab`, detection
off, glob forms (bare name, `/`-relative, braces, negation, escaped folder
characters), a numeric range problem, unknown properties and values.

Review gate: `just check`.

**Implementation context:** new `extensions/@knot/project-settings/src/editorconfig.ts`
with its test beside `test/extension.test.ts`. Reuse the escaping in `below()`
from `src/extension.ts` (move it to a shared helper). Scopes are
`{ path }`, matched by `compile_path_glob` in `crates/knot-model/src/settings.rs`
(`literal_separator`: `*` stays within a folder).

**Model:** Sonnet.

### 2. Load, watch, and order `.editorconfig` with the project files

Deliverables: `load(folder)` writes the folder's `.editorconfig` writes, then
its `.knot/settings.json`, into the same `Written` record, so `reload` takes
back and reapplies both and keeps nested folders after; the folder watcher
also reloads when `.editorconfig` changes, appears, or goes away. Update
[settings](../settings.md#project-settings), the package description in
`knot.jsonc`, [extension host](../architecture/extension-host.md), and the
project-settings decision in
[commands and settings](../decisions/commands-and-settings.md#project-settings).

Validation: package tests that a nearer `.editorconfig` beats a farther
one, `.knot/settings.json` beats `.editorconfig` in the same folder, an
editorconfig tab size beats a detected document value written earlier,
and editing or deleting the file reloads.

Review gate: `just check`; open a file under a folder whose `.editorconfig`
sets `indent_style = tab` and `indent_size = 2` for `*.md`, and check the
status bar shows Tabs: 2 and that editing the file updates it.

**Implementation context:** `load`, `reload`, and `scan` in
`extensions/@knot/project-settings/src/extension.ts`; the folder watch filter
in `scan` only reacts to `.knot` today. Tests use `knot/testing`
(`seedFile`, `addDocument`, `notices`) as `test/extension.test.ts` does.

**Model:** Sonnet.
