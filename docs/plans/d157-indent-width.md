# D157 — Indent width separate from tab width

Source: [roadmap D157](../roadmap.md). Related: [indentation decisions](../decisions/editing.md),
[status bar decisions](../decisions/semantic-ui.md), [project settings](../settings.md#project-settings).

## Outcome

A new `editor.indentSize` setting says how far indentation steps, and
`editor.tabSize` only says how wide a tab displays. Its default, `"tabSize"`,
follows the tab size, so nothing changes unless the two settings differ. A
GNU-style C file (indent 4, tab 8, tabs on) edits correctly: one level is 4
spaces, two levels are one tab.

## Design

- **Setting**: `editor.indentSize` is `number | "tabSize"`, default
  `"tabSize"`, as in VS Code. Settings gain an `integerOrString` type; text
  is read at use like `editor.renderWhitespace`, so any text follows the tab
  size of the same scope.
- **Indent unit**: `IndentUnit` holds an indent width and a tab width. With
  tabs on, indentation at a given column is tabs for each full tab stop, then
  spaces for the rest, as with Vim's `noexpandtab`. Indent, outdent, Tab,
  deleting one unit, reindent, and Enter rebuild a line's leading whitespace
  from its target column rather than adding or removing one `\t`. Outdent
  and Backspace delete trailing spaces when they reach the previous level;
  Backspace never splits a tab.
- **Conversion**: to spaces expands tabs at the tab width. To tabs packs the
  columns into tabs at the tab width, keeping leftover spaces.
- **Detection** writes the document's `editor.indentSize` (not `tabSize`), so
  stray tabs in a space-indented file keep the default display width.
- **Status bar**: shows `Spaces: 2` or `Tab Size: 4` as today, and
  `Indent: 4, Tab: 8` when the two differ. The picker gets a separate "Change
  Tab Display Size" entry next to the indent size.
- **API**: `DocumentInfo.indentation` becomes `{ style, indentSize, tabSize }`.
- **Packages**: Vim's `shiftwidth` writes `indentSize` and `tabstop` writes
  `tabSize`. EditorConfig's `indent_size` maps to `indentSize`
  (`indent_size = tab` maps to `"tabSize"`), and `tab_width` maps to `tabSize`.

## Exclusions

- No detection of mixed GNU-style files: a mixed file still falls back to the
  defaults.
- No `softtabstop`-style setting.

## Checkpoints

### 1. Indent size setting and indentation edits 🚧

Deliverables: the new setting type, `editor.indentSize` with its resolution,
and the indent width flowing into every indentation edit, including mixed
tabs and spaces.

Validation: settings tests for the new type and `"tabSize"` resolution across
scopes. `knot-model` indentation tests for indent, outdent, Tab, delete-unit,
reindent, and Enter with indent 4, tab 8, tabs on. One app test showing a
document-scoped `indentSize` reaching the editor.

Review gate: in `post-init.js`, set indent 4, tab 8, tabs on for C. Then open
a C file and check that Tab, Shift-Tab, and Enter inside nested blocks give
4 spaces, then one tab, then a tab plus 4 spaces.

**Implementation context**: `SettingType` in `crates/knot-model/src/settings.rs`
(add the variant, `parse`/`name`/`accepts`, the definition next to
`EDITOR_TAB_SIZE`), the type list in `crates/knot-host/src/js/knot.d.ts` and
the extension setting-declaration validation. Resolve it in
`src/app/settings.rs` next to `editor_tab_size`. Then add `indent_size` to
`EditorSettings` in `crates/knot-model/src/editor.rs`, filled where
`src/app/editor.rs:1218` fills `tab_size`. `IndentUnit` and its edits live in
`crates/knot-model/src/indentation.rs`; its callers are in
`crates/knot-model/src/editor/indentation.rs`, and `indent_unit()` is in
`editor/rows.rs`. Update the indentation section of `docs/decisions/editing.md`.

**Model:** Opus. The mixed tab/space rebuilding touches every indentation edit
and has subtle column cases.

### 2. Detection, conversion, and the API

Deliverables: detection writes `editor.indentSize`, and resetting a document's
indentation resets both settings. The conversion commands handle differing
widths. `DocumentInfo.indentation` reports both widths.

Validation: `src/app/documents.rs` detection tests, conversion tests in
`knot-model`, and the observation product test for `DocumentInfo`.

Review gate: open a 2-space file with a stray tab and check that the tab shows
4 wide. Run both Convert Indentation commands on a GNU-style file.

**Implementation context**: `detect_document_indentation` in
`src/app/documents.rs`, plus `set_`/`reset_document_tab_size` in
`src/app/settings.rs` (add indent-size twins) and the caller in
`src/app/product/driver/editing.rs`. The conversion is the `IndentUnit`
override in `crates/knot-model/src/editor/indentation.rs`. `IndentationInfo` is
in `crates/knot-protocol/src/lib.rs`, filled at
`src/app/extensions/host.rs:5025`, and typed in `knot.d.ts`.

**Model:** Sonnet.

### 3. Status bar, Vim, and EditorConfig

Deliverables: the status bar item and picker from the design, Vim
`tabstop`/`shiftwidth`, and the EditorConfig mapping.

Validation: `extensions/@knot/chrome/test/extension.test.ts`,
`crates/knot-ext-vim/tests/vim/vim.rs`, and the project-settings tests (TS and
`crates/knot-ext-workbench/tests/workbench/project_settings.rs`).

Review gate: `:set sw=4 ts=8 noet` in Vim mode changes the status bar to
`Indent: 4, Tab: 8`. Change both sizes from the picker. A folder with
`.editorconfig` `indent_size = 4` / `tab_width = 8` shows the same.

**Implementation context**: `extensions/@knot/chrome/src/extension.ts`
(indentation item, picker near line 200), `extensions/@knot/vim/src/command-line.ts`
(`SIZE` at line 620), and `extensions/@knot/project-settings/src/editorconfig.ts`
(size ordering at line 53). Update `docs/settings.md` and the picker paragraph
of `docs/decisions/semantic-ui.md`.

**Model:** Sonnet.
