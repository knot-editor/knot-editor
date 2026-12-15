# D145 — Virtual text and inlay hints

Status: 🚧 planned. Source: [roadmap D145](../roadmap.md).

## Outcome

Extensions draw text that is not in the buffer:

- inline, before or after a range, pushing the real text aside (inlay hints
  such as `: i32` or parameter names, later inline suggestions);
- after a line's content (diagnostic messages, blame);
- right-aligned at the text area's edge.

The text follows edits like any contribution, shows a hover, and runs the
contribution's command on a click.

## Design

- **Extend the existing contributions, add no new path.** `EditorContribution`
  (buffer-wide) and `ViewDecoration` (one view) gain an optional
  `virtualText: { text: string | TextPiece[], placement, hover? }`. Revision
  checks, anchoring, replacement, and lifecycle teardown are the ones those
  sets already have. An LSP client pulls hints for `viewport()` and pushes
  them; a pull provider can be added later on top.
- **Placements:** `before` (at the range's start), `after` (at its end),
  `endOfLine` (after the content of the range's last line), `rightAligned`
  (at the right edge on the last line's last row; after the content when the
  content reaches that far, as Neovim does).
- **Style:** pieces use `TextPiece`; a piece without a color paints with a
  new native `editor.virtualText` key.
- **Hover and click** are per contribution: `hover` on the virtual text, and
  the contribution's existing `command`. No per-piece commands.
- **End-of-line and right-aligned text** need no column mapping: it paints
  after the row, never wraps, and clips at the view's edge.
- **Inline text** counts as display cells. A per-editor display layer in
  `knot-model` maps buffer columns to display columns per line; wrapping,
  row text, caret geometry, and hit testing go through it. The caret steps
  over inline text as one unit and never rests inside it. It is not
  selectable and not copied.
- **Caret side (assumption):** virtual text hugs the outside of its range.
  With the caret at a `before` text's offset it is drawn after the text,
  beside the real character; at an `after` text's offset, before it.
  Inserting there types into the buffer on the caret's side.

## Exclusions

- Overlay placement (no consumer).
- Replace placement, hiding a range's text behind virtual text: D201.
- Multi-line virtual lines; block rows cover whole lines, D239 extends them.
- A pull-based inlay-hint provider, per-piece commands, wrapping end-of-line
  text, selecting or copying virtual text.

## Deferred decisions

- Whether inline text gets a background key, as VS Code's inlay hints do:
  decide at checkpoint 4's review.

## Checkpoints

### 1. End-of-line and right-aligned virtual text 🚧

Deliverables: the `virtualText` field on both contribution kinds (protocol,
`knot.d.ts`, handlers, validation), projected per line by the editor beside
`RenderedDecoration`; painting after the row and at the right edge, clipped;
the `editor.virtualText` color key; docs in
[semantic UI](../architecture/semantic-ui.md) and the extension guide. Inline
placements are rejected until checkpoint 3: the placement enum has only
`endOfLine` and `rightAligned` for now. Virtual text, like a gutter mark,
owns its contribution's command, so the range's text is not clickable.

Validation: model tests for projection (edits move it, deletion of the range
removes it, view sets only in their view, teardown clears it); a product test
that a contribution's text reaches the rendered editor.

Review gate: Try: commands in `post-init.js` that set end-of-line and
right-aligned text on the current line of the focused editor; check a long
line, wrapping on, and a split.

Implementation context: `EditorContribution` in
`crates/knot-protocol/src/lib.rs`; `ViewDecoration` and its set in
`crates/knot-model/src/editor/decorations.rs`; projection in
`project_contributions` (`crates/knot-model/src/editor.rs`); handlers near
`editor_set_decorations` in `src/app/extensions/host/handlers.rs` and the
contributions `replace` handler; painting in `src/app/editor/paint.rs`
after the row text, mirroring the fold placeholder's `…`; color keys in
`crates/knot-model/src/theme.rs`; types in
`crates/knot-host/src/js/knot.d.ts`.

**Model:** Sonnet.

### 2. Hover and click on end-of-line text

Deliverables: a tooltip with `hover` over the painted text, and a click that
runs the contribution's command (view decorations have none) without moving
the caret.

Validation: editor tests for hit regions and the dispatched
`EditorContributionAction`.

Review gate: the checkpoint 1 Try: commands, extended with hover and a
command that shows a notification.

Implementation context: gutter mark tooltips and `EditorContributionAction`
in `src/app/editor/gutter.rs` and `input.rs`; the fold placeholder's
recorded bounds (`fold_placeholders` in `view.rs`) as the pattern for
recording painted regions; `src/app/tooltip.rs`.

**Model:** Sonnet.

### 3. Inline display layer in the model

Deliverables: per line, the inline texts in display order and a mapping
between buffer and display columns; the wrap map wraps display text; row
queries, `position`, `row_of`, and horizontal and vertical caret movement go
through it, stepping over inline text; `before` and `after` placements
accepted by the API (painted in checkpoint 4).

Validation: wrap tests that inline cells wrap and rewrap like text (extend
the incremental rewrap property tests); movement tests that the caret never
lands inside inline text; edit tests at an inlay's offset for the caret side.

Review gate: tests only; review the mapping's shape and its cost on large
files (lines without inline text pay nothing).

Implementation context: `crates/knot-model/src/editor/wrap.rs` (`wrap_line`
takes display text; `rewrap`, `edit`), `rows.rs`, `text.rs`, and the
movement code in `editing.rs`; folds and block rows as the existing examples
of view-only geometry in the wrap map.

**Model:** Opus: a new core mapping under wrapping, rows, and caret
movement, with incremental rewrap invariants.

### 4. Inline painting and hit testing

Deliverables: rows paint inline text in its style among the syntax and
decoration runs; caret, selection, decoration quads, and bracket matches use
display columns; `column_for_x` maps a click on inline text to its outside
edge; hover and click on inline text as in checkpoint 2.

Validation: editor view tests for caret x, selection geometry, and clicks
around an inlay, with wrapping on and off.

Review gate: Try: commands that add parameter-name and type hints to the
current line; type, select, and click around them, wrapped and unwrapped,
with right-to-left text left out.

Implementation context: `src/app/editor/layout.rs` (`row_text`,
`row_runs`, `runs_for`, `caret_x`, `column_for_x`, `expand_tabs_mapped`),
`paint.rs` quads, and `input.rs`.

**Model:** Opus: geometry shared by every paint and hit-test path.
