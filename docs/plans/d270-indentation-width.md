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

### 1. Detect and apply the width ✅

Done: `indentation::detect` returns style and width, and load and Detect
Indentation from Content write the width as the document's `editor.tabSize`
([editing decisions](../decisions/editing.md),
[editor views](../architecture/editor-and-languages.md#editor-views)). The
bundled language case driver keeps only the detected style, because its reindent
cases expect the default width.

### 2. `editor.detectIndentation` ✅

Done: `editor.detectIndentation` gates detection on load in the document's scope; the explicit command ignores it ([settings](../settings.md), [editor views](../architecture/editor-and-languages.md#editor-views)).
