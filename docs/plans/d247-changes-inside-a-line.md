# D247 — Changes inside a line

Source: [roadmap D247](../roadmap.md). Related:
[line diff](../architecture/core-and-buffers.md#line-diff) and its
[decision](../decisions/core-and-buffers.md#line-diff-for-extensions),
[the diff package](../architecture/version-control.md#the-diff-package),
[hunk popup](../architecture/version-control.md#hunk-popup),
[composite views](../decisions/workbench-and-lifecycle.md#composite-views-and-the-diff-package).

## Outcome

Fixing one identifier no longer shows only a whole blue line. In a diff (both
layouts) and in the hunk popup, the words that changed within a replacement
hunk get a stronger background: red on the original text, green on the
modified text, over the existing line band.

## Design

- **Word tokens.** A token is a run of word characters (Unicode alphanumerics
  and `_`), a run of whitespace, a line break, or any other single character.
  Tokens are diffed with imara-diff Histogram, as lines are. This matches
  IntelliJ, Zed, and GitHub. VS Code diffs by character and widens to words,
  which gives scattered single-letter matches.
- **Whole hunk.** Each replacement hunk (lines on both sides) is diffed as one
  token sequence over all its lines, as IntelliJ does, so lines that were split
  or joined still match. No line pairing is needed. Hunks over 100 lines on
  either side keep only their line band. Insertions and removals have no inner
  ranges, because the band already says everything.
- **Ranges.** The changed tokens become byte ranges, absolute in each side's
  text, so they serve directly as decoration ranges at the revision `diff()`
  returns. Adjacent changed runs merge into one range, and a range never
  includes a line break, so it is split at each line end. With
  `ignoreWhitespace`, whitespace tokens are left out of the comparison and are
  never highlighted.
- **API.** `diff(old, updated, { inline: true })` adds `oldRanges` and
  `newRanges` to each replacement hunk under the cap. Without `inline` (the
  gutter's 150 ms diff) nothing changes. The work runs in the same
  background-executor task as the line diff, so it adds no extra round trip.
  `line_hunks` stays line-only, and a separate `knot_model::diff` function
  computes the inner ranges of one hunk.
- **Colors.** Native `diff.removed.inline` and `diff.added.inline` sit next to
  the `diff.*.background` keys. `@knot/diff` defines their dimmer `.staged`
  forms, used for staged hunks like the existing ones.
- **Painting.**
  - Side by side, and the modified editor inline: `background` view
    decorations, added next to the line bands.
  - Inline layout's original lines: `EditorBlockRows` gains `highlights`
    (byte ranges of the source buffer, each with a color key), painted behind
    the block's text.
  - Hunk popup: background contributions on the baseline buffer, and view
    decorations on the document's editor over the current lines. Both are set
    when the popup opens or moves and cleared when it closes. The popup
    already closes on any edit, so they never go stale.

## Exclusions

- A marker for text that one side lacks within a line (a zero-width inner
  change). Only the other side's text is painted.
- Inner ranges in the change gutter or its hover.
- A setting to switch between word, character, or no inner highlighting.

## Checkpoints

### 1. 🚧 Word ranges in `diff()`

Deliverables: tokenizer and inner-range function in `knot_model::diff`;
`inline` option and `oldRanges`/`newRanges` on the protocol, handler, and
`knot.d.ts`; native `diff.removed.inline` and `diff.added.inline` colors;
docs (`architecture/core-and-buffers.md` line diff, the line-diff decision
recording word tokens, whole-hunk comparison, and red/green colors, and the
`diff()` doc comment, which today says changes inside a line are not
reported).

Validation: model unit tests for tokens (identifiers, punctuation, Unicode,
whitespace runs), a renamed identifier, a joined and a split line, ranges
never spanning a line break, multi-byte offsets, `ignoreWhitespace`, and the
cap; a product API test in `src/app/product/tests/editor_api.rs` beside the
existing `ignoreWhitespace` test, for string and buffer sides, with and without
`inline`.

Review gate: run `Try: Inline Diff` (added to `post-init.js`), which diffs two
fixed strings with `inline` and shows the ranges with their text as a notice.

**Implementation context:**
- `crates/knot-model/src/diff.rs`: add `inline_ranges(old_hunk_text,
  new_hunk_text, options) -> (Vec<Range<usize>>, Vec<Range<usize>>)` over
  tokens (an `InternedInput` of tokens, mirroring `line_hunks`), plus a helper
  that maps a `LineHunk` to its byte span in each text and offsets the ranges.
  Tests live in the same module's `tests`. `hunk_decorations` there is used
  only by tests, so leave it alone.
- `crates/knot-protocol/src/lib.rs` (`DiffHunk` ≈ line 1440): optional
  `old_ranges`/`new_ranges: Option<Vec<ByteRange>>`, skipped when absent.
- `src/app/extensions/host/handlers.rs` (`DiffArguments` and the diff handler
  ≈ line 1230): decode `inline`, and compute the ranges in the same
  `background_executor().spawn`.
- `crates/knot-host/src/js/knot.d.ts` (≈ line 4320): `DiffHunk`,
  `DiffOptions.inline`, and the `diff` doc comment.
- `crates/knot-model/src/theme.rs` (≈ line 232): two keys after
  `DIFF_*_BACKGROUND`, stronger than those bands (about twice the alpha).

**Model:** Sonnet.

### 2. Word highlights in diff tabs

Deliverables: `@knot/diff` requests `inline` and paints the ranges as
`background` view decorations on both editors, so the modified editor gets them
in both layouts. It also defines `diff.removed.inline.staged` and
`diff.added.inline.staged`. Docs: `architecture/version-control.md` (the diff
package).

Validation: `extensions/@knot/diff/test/hunks.test.ts` covers
`decorationsOf` emitting inner ranges per side, staged dimming, and their
absence for insertions and removals; one product test in
`crates/knot-ext-vcs/tests/vcs/compare.rs` reads the decorations of a diff tab
with a one-word change.

Review gate: edit one word of a tracked file and run Show Diff (Cmd+D). Check
both sides, then toggle Ignore Whitespace and change only indentation. Stage
the hunk (it dims) and toggle the layout to inline (only the modified lines are
highlighted until checkpoint 3).

**Implementation context:**
- `extensions/@knot/diff/src/hunks.ts`: in `decorationsOf`, push one
  `background` item per range after the hunk's line band (same `dimmed`
  helper).
- `extensions/@knot/diff/src/extension.ts` (≈ line 440–475): pass
  `inline: true` to `diff()` next to `ignoreWhitespace`.
- `extensions/@knot/diff/src/colors.ts`: the two `.staged` keys, mirroring the
  existing ones.

**Model:** Sonnet.

### 3. Word highlights in inline blocks

Deliverables: an `EditorBlockRows.highlights` array of `{ range, color }`,
with byte ranges in the source buffer, validated and painted behind the block
text after the band. `@knot/diff`'s `blocksOf` passes the original side's
ranges. Docs: `knot.d.ts` `EditorBlockRows`, and the inline paragraph in
`architecture/version-control.md`.

Validation: editor block tests (`src/app/editor/tests/blocks.rs`) for
highlights mapped to block lines, including ranges spanning two block lines and
ranges outside the shown lines being ignored; a decode test for an invalid
range; a `blocksOf` unit test; and the product API test in `editor_api.rs` for
`setBlocks` with highlights.

Review gate: in an inline diff with a one-word change, the removed word is red
in the block row and the added word green below it. Check that a staged hunk
dims both.

**Implementation context:**
- `src/app/extensions/host/handlers.rs` (`BlockRowsWire` ≈ line 4549,
  `SetBlocksArguments` decode): add `highlights`, and check that `start <= end`.
- `src/app/editor.rs`: `BlockRows` (≈ line 150) and `block_line` (≈ line 168)
  carry per-line highlight spans relative to the line, mirroring how syntax
  `highlights` are already cut per block line.
- `src/app/editor/layout.rs` `block_paint` (≈ line 184) and
  `src/app/editor/paint.rs` (block band ≈ line 726): paint the spans as
  backgrounds, the way a `background` decoration paints for text rows.
- `extensions/@knot/diff/src/hunks.ts` `blocksOf`.

**Model:** Sonnet.

### 4. Word highlights in the hunk popup

Deliverables: when `@knot/vcs` opens or moves the popup on a replacement hunk,
it requests the ranges with `inline` and paints the baseline buffer's ranges as
contributions (red) and the current lines' ranges as view decorations on the
document's editor (green). It clears them when the popup closes or moves.
Docs: drop "Changes inside a line are not highlighted" from the hunk popup
section and describe the highlights.

Validation: `extensions/@knot/vcs/test/hunk.test.ts` checks the contributions
and decorations for a one-word change, none for an insertion, and that they
are cleared on close and replaced on a move. One product test in
`crates/knot-ext-vcs/tests/vcs/popup.rs` over `fake.js`.

Review gate: change one word of a tracked file, click the gutter mark, and
check the red word in the popup and the green word in the text. Then press Next
Hunk, Escape, and type in the line, and check the highlights follow or
disappear.

**Implementation context:**
- `extensions/@knot/vcs/src/extension.ts` `openPopup` (≈ line 506) and
  `closePopup`: the baseline buffer already receives a `line` contribution
  here. Add the ranges (offset into the popup's baseline text) beside it.
  Diff the follow's baseline against the buffer with `inline`, take the hunk
  with the same lines, and drop the result if the buffer's revision moved.
  Set the editor's view decorations with `ifRevision`.
- The popup's `editor` (`workbench.editor(view)`) is the document view, and
  plain editors set no other view decorations. Diff tabs never open the popup.

**Model:** Sonnet.
