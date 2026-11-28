# D225 — Gutter mark tooltips

Source: [roadmap D225](../roadmap.md). References:
[semantic UI](../architecture/semantic-ui.md#semantic-extension-ui),
[editor views](../architecture/editor-and-languages.md#editor-views),
[editor gutter decision](../decisions/editing.md#editor-gutter),
[version control](../architecture/version-control.md#gutter).

## Outcome

Hovering a gutter mark shows a tooltip with the message its contribution
carries. The change gutter uses it: hovering a hunk's bar or wedge says what
changed, such as "2 lines added", "3 lines changed", or "1 line removed",
with ", staged" when the index already holds it.

## Design

- **API.** `GutterMark` gains an optional `hover: string`:
  `gutter: { color, style, hover? }`. It lives on the mark, not on the
  contribution, because text hover belongs to the provider-driven popovers
  D067 will use. Since the field is on the mark, view decorations
  (`editor.setDecorations`) accept it too.
- **Content.** Plain text, newlines allowed; no markdown or links. An empty
  string is rejected like other empty strings in contribution validation.
- **Which message.** A lane shows one mark per line, and the tooltip shows
  the message of the mark painted under the pointer, the same rule a click
  follows. A bar covering several lines shows its message on each of them;
  a deletion wedge's hit area is the line its wedge is drawn on. Hidden or
  folded lines have none.
- **Rendering.** gpui-component's `Tooltip`, so delay and styling match
  every other tooltip. The editor view renders one invisible, absolutely
  positioned element with an `id` and `.tooltip(...)` over each visible
  marked row of the marker and bar lanes that carries a message, beside
  `EditorElement`. These elements must not take the pointer away from the
  gutter's own click, drag, and hover handling (fold chevrons, mark clicks,
  line-number selection).

## Exclusions

- Hover on decorated text, rich or interactive tooltip content, and hover
  providers (D067 uses editor popovers for those).
- Tooltips on `@knot/diff` deletion wedges and on fold chevrons or line
  numbers.

## Deferred

- Whether a message should also say what a click does: decided once a
  second consumer exists.

## Checkpoints

### 1. Hover messages on gutter marks

Implemented ✅; awaiting the review gate (`Try: gutter tooltips`).

Deliverables: `hover` on `GutterMark` through protocol, host validation,
model, and view; the tooltip over marker and bar lanes; API docs.

Implementation context:
- Protocol: `GutterMark` in `crates/knot-protocol/src/lib.rs` gains
  `hover: Option<String>` (serde default). `GutterMark::new` keeps its shape;
  callers that want a message set the field.
- Host: `gutterMark` in `crates/knot-host/src/js/bootstrap.ts` validates the
  optional nonempty string; `GutterMark` in `crates/knot-host/src/js/knot.d.ts`
  documents it. Marshal tests live in `src/app/extensions/host/engine_tests.rs`.
- Model: `RenderedGutterMarker` in `crates/knot-model/src/editor.rs` carries
  the message; `project_contributions` in the same file builds it, called
  from `crates/knot-model/src/editor/decorations.rs`. Model tests in
  `crates/knot-model/src/editor/tests/decorations.rs`.
- View: the lane layout and row geometry are in `src/app/editor/gutter.rs`;
  `render` in `src/app/editor/paint.rs` adds the hit elements next to
  `EditorElement`, as `zones` and `popovers` are layered. Mirror the
  tooltip use in `src/app/tree_view.rs` (`gpui_component::tooltip::Tooltip`).
  Pointer handling to keep intact is in `src/app/editor/input.rs`
  (`on_mouse_move`, `gutter_hovered`, mark clicks).
- Tests: `src/app/editor/tests/gutter.rs` for which rows get a message
  (most severe painted mark, bar spanning lines, wedge row, folded lines),
  and a click through the hit area still running the mark's command
  (`src/app/product/tests/contribution_clicks.rs`).
- Docs: gutter paragraphs in `docs/architecture/semantic-ui.md` and
  `docs/architecture/editor-and-languages.md`; replace "Marker tooltips wait
  for a consumer" in `docs/decisions/editing.md` with the rationale for a
  mark-level plain-text message; the gutter mark description in
  `docs/extension-api/languages-and-themes.md`.

Validation: `just check`.

Review gate: a `Try:` command in `post-init.js` that contributes marks with
messages (dot, multi-line bar, deletion, one without a message) to the active
buffer; check the tooltips and that clicks, drag selection, and fold
chevrons behave as before.

### 2. Change gutter summaries

Deliverables: `@knot/vcs` sets a hover summary on each hunk's mark.

Implementation context:
- `contributionsOf` in `extensions/@knot/vcs/src/gutter.ts` adds
  `hover` from the hunk's new and old line counts and its staged flag:
  "N line(s) added" for an insertion, "N line(s) changed" for a replacement
  (the new line count), "N line(s) removed" for a removal, plus ", staged".
- Tests: `extensions/@knot/vcs/test/gutter.test.ts` for the summaries;
  extend `crates/knot-ext-vcs/tests/vcs/gutter.rs` to read the message from
  the rendered marks.
- Docs: the gutter section of `docs/architecture/version-control.md`.

Validation: `just check`.

Review gate: a `Try:` command or a real repository edit; hover added,
changed, removed, and staged hunks.

Release note: hovering a gutter mark shows what it means, such as how many
lines a change added.
