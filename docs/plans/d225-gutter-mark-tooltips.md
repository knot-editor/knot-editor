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

### 1. Hover messages on gutter marks ✅

Done and reviewed: `hover` on `GutterMark` through protocol, host, model, and
view, with tooltips over marker and bar lane cells. See
[semantic UI](../architecture/semantic-ui.md#semantic-extension-ui),
[editor views](../architecture/editor-and-languages.md#editor-views), and the
[editor gutter decision](../decisions/editing.md#editor-gutter).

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
