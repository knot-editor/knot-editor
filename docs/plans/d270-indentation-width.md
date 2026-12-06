# D270 — Detect the indentation width

Source: [roadmap D270](../roadmap.md). Related:
[editing decisions](../decisions/editing.md) (indentation style detection),
[editor views](../architecture/editor-and-languages.md#editor-views).

## Outcome

A document indented with two spaces indents by two on Enter, Tab, outdent, and
reindent, and the status bar shows `Spaces: 2`, without any setting. Users can
turn detection off globally or per language with `editor.detectIndentation`.

## Design

- **Algorithm.** VS Code's `guessIndentation`: for each non-blank line that
  detection already counts (block-comment continuations stay excluded), take
  the difference in leading spaces from the previous counted line, and count
  the differences 1–8. The width is the most frequent of 2, 4, 6, 8, 3, 5, 7
  (in that order on ties); when 4 wins but 2 occurs at least half as often,
  the width is 2. No difference counted means no width. `indentation::detect`
  returns style and width from the same pass over the first
  `DETECTION_LINES` lines.
- **Setting.** The width is written as the document's own `editor.tabSize`,
  as VS Code does; there is no separate `indentSize`. EditorConfig (D090) maps
  `indent_size` onto it.
- **Independence.** Style and width are written independently. A tab-indented
  document gets no width (tab size is then only display width, owned by the
  language and global settings). An unclear width writes nothing, so the
  language and global values apply.
- **Re-detect.** Detect Indentation from Content keeps resetting both document
  values first, then detects both again.
- **Opt-out.** `editor.detectIndentation` (boolean, default true), resolved in
  the document's scope (language included), gates detection on load. The
  explicit Detect Indentation from Content command ignores it, as in VS Code.

## Exclusions

- A separate `editor.indentSize` distinct from tab display width.
- Re-detecting on later edits, or detecting files created empty.

## Checkpoints

### 1. Detect and apply the width 🚧

Deliverables: width detection in the model; on load and on Detect Indentation
from Content, a detected width becomes the document's `editor.tabSize`; docs
updated (`decisions/editing.md` indentation paragraph and its pointer to D090,
`architecture/editor-and-languages.md` editor views paragraph,
`editor.insertSpaces`/`editor.tabSize` docs in `knot.d.ts` and the setting
descriptions).

Validation: unit tests for the algorithm (2-, 3-, 4-, 8-space files, the 2-vs-4
rule, dedent-only deltas, alignment and comment lines, tab files yield no
width, a file with no indented lines); buffer test for the combined detection;
app test that a two-space document resolves `editor.tabSize` to 2 and a tab
document keeps the language/global value; command test that re-detecting after
a user write restores the detected width, and drops it when the text no longer
shows one.

Review gate: open a two-space file (for example a `.json` or `.yaml` in the
repo) and press Enter inside a block, Tab, and Shift-Tab; check the status bar
shows `Spaces: 2`; run "Detect Indentation from Content" after changing the
size from the status bar picker.

**Implementation context:**
- `crates/knot-model/src/indentation.rs`: replace `detect` with a function
  returning a small `DetectedIndentation { style: Option<IndentStyle>, width:
  Option<usize> }`; tests in the same module.
- `crates/knot-model/src/buffer.rs` `detect_indent_style` (≈ line 849) and its
  test in `buffer/tests.rs` (≈ line 1004): return the combined result.
- `src/app/documents.rs` `detect_indentation` (≈ line 280): also write the
  width; add `set_document_tab_size` beside `set_document_insert_spaces` in
  `src/app/settings.rs` (mirror it). `reset_document_indentation` already
  resets both keys; `EditorEffect::DetectIndentation` in `src/app/editor.rs`
  (≈ line 325) needs no change.
- Existing tests: `src/app/editor/tests/indentation.rs`,
  `src/app/product/driver/editing.rs` (≈ line 82),
  `src/app/product/tests/observation.rs` (`indentation` observation).

**Model:** Sonnet.

### 2. `editor.detectIndentation`

Deliverables: the setting, honored on load in the document's scope, ignored by
the explicit command; documented in `knot.d.ts` and the architecture paragraph.

Validation: app tests that a global `false` and a language-scoped `false` skip
detection on load (style and width both stay at the resolved values), and that
Detect Indentation from Content still detects with the setting off.

Review gate: set `editor.detectIndentation` to false for one language in
`init.js`, open a two-space file of that language and of another one, and
compare the status bar.

**Implementation context:**
- `crates/knot-model/src/settings.rs`: add `EDITOR_DETECT_INDENTATION` and its
  `SettingDefinition` next to `EDITOR_INSERT_SPACES` (≈ line 372); add the key
  to the settings map in `knot.d.ts` (≈ line 492).
- `src/app/documents.rs` (≈ line 267): on load, resolve the setting in the
  document's scope; mirror `document_scope` in `src/app/autosave.rs` (≈ line
  72) for building it with the effective language. Verify the effective
  language is set when the document enters the collection; if not, detection
  must run once it is. The command path (`EditorEffect::DetectIndentation`)
  calls detection without the check.

**Model:** Sonnet.
