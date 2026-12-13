# D246 — Render whitespace

Source: [roadmap D246](../roadmap.md). Touches
[editor and languages](../architecture/editor-and-languages.md#editor-views)
and [semantic UI](../architecture/semantic-ui.md) (theme colors).

## Outcome

Editors can show spaces as dimmed dots and tabs as arrows, so trailing
whitespace and mixed indentation become visible. Diff tabs get the same,
since their sides are ordinary editor views.

## Design

- **Setting** `editor.renderWhitespace`, a text setting resolved in the
  view's scope like `editor.softWrap`. Values are cumulative, each showing
  what the previous one shows:
  - `none` (default): nothing.
  - `selection`: whitespace inside the selection.
  - `trailing`: trailing whitespace, plus whitespace inside the selection.
    A whitespace-only line is all trailing.
  - `all`: every space and tab.
- **Which characters:** ASCII space and tab only.
- **Marker computation** is model code: a pure function in `knot-model` takes
  a row's text, its byte range within the line, the line's trailing-whitespace
  start, the selection's span on the row, and the mode, and returns the byte
  ranges and kinds (space or tab) to mark.
- **Painting:** the view shapes `·` and `→` once per paint and paints them at
  each marked character's x, in the new theme color `editor.whitespace`, after
  the selection and before the text. A space's dot is centered in its cell; a
  tab's arrow is centered in the tab's expanded width. The text's shaping and
  width do not change. Block rows (the inline diff's original lines) get
  markers by the same rule, without the selection.
- **Command** `editor.toggle-render-whitespace` ("Toggle Render Whitespace"),
  mirroring Toggle Soft Wrap: it writes a document-scoped value, `all` when the
  resolved value is `none` and `none` otherwise; a view without a document
  reports it unavailable. No default keybinding.

## Exclusions

- Other Unicode spaces (no-break, zero-width, …): a separate invisible-
  character feature.
- `boundary` mode and per-kind flags (leading/inner/trailing).
- Indent guides.

## Checkpoints

### 1. Setting, color, and painting 🚧

Deliverables: `editor.renderWhitespace` registered; `editor.whitespace` theme
color; the marker function; painting in editor rows and block rows, with soft
wrap and the 10,000-byte shown-row cap respected.

**Implementation context:**
- Setting: `crates/knot-model/src/settings.rs`, a `text(...)` definition next
  to `EDITOR_LINE_NUMBERS`; a resolver in `src/app/settings.rs` beside
  `editor_soft_wrap`.
- Color: `crates/knot-model/src/theme.rs`, next to `EDITOR_RULER`, with dark
  and light defaults dimmer than `editor.lineNumber`.
- Marker function: new `crates/knot-model/src/editor/whitespace.rs`, exported
  from `editor.rs`.
- Painting: `src/app/editor/paint.rs`. Resolve the mode with the rulers
  (around line 411); paint markers after the selection highlight and brackets
  and before the text loops (around line 829), using `x_at` for rows and
  `x_for_index_dir` for block rows, so tab expansion
  (`src/app/editor/layout.rs`, `expand_tabs_mapped`) and wrapping need no
  special handling.

**Validation:** unit tests of the marker function: each mode, tabs vs spaces,
whitespace-only lines, a wrapped row that starts or ends inside trailing
whitespace, a selection that covers part of a row. An editor test in
`src/app/editor/tests.rs` only if the paint path can be checked without a
window; otherwise manual.

**Review gate:** set `editor.renderWhitespace` to each value in settings and
look at a file with trailing spaces and tab indentation, with soft wrap on and
off, and in a diff tab (side by side and inline).

**Model:** Sonnet.

### 2. Toggle command

Deliverables: `editor.toggle-render-whitespace` with its effect and a
document-scoped setting write.

**Implementation context:** mirror Toggle Soft Wrap end to end:
`TOGGLE_SOFT_WRAP_COMMAND` in `crates/knot-model/src/editor/commands.rs`,
`toggle_soft_wrap` in `crates/knot-model/src/editor/editing.rs`,
`EditorEffect::SetDocumentSoftWrap` in `crates/knot-model/src/editor.rs`, its
handling in `src/app/editor.rs` (around line 345),
`set_document_soft_wrap` in `src/app/settings.rs`, and the `#[command]` in
`src/app/editor/native_commands.rs`. The editor already receives the resolved
settings it toggles from; add the mode there.

**Validation:** model tests for the toggle (`none` → `all`, `trailing` →
`none`, unavailable without a document) beside the soft-wrap toggle tests;
`editor-and-languages.md` gains a paragraph on rendering whitespace.

**Review gate:** run Toggle Render Whitespace from the palette in two
documents and confirm only the active one changes.

**Model:** Sonnet.
