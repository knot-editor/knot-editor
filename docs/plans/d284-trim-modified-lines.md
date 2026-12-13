# D284 — Trim trailing whitespace on modified lines only

Status: 🚧 approved, in progress. Plans [roadmap](../roadmap.md) item D284.

## Outcome

`files.trimTrailingWhitespace` takes `off`, `modified`, or `all`, with
`modified` as the default. With `modified`, saving trims only the lines that
differ from the version-control baseline, the lines the change gutter marks as
added or changed. A file with no gutter (outside any repository, ignored, or
binary) is not trimmed. An untracked file is one added hunk, so all of it is
trimmed. The cursor line keeps its whitespace, as it does now.

## Design

- **One mechanism: the gutter's hunks.** `@knot/vcs` already diffs every
  document and publishes one contribution per hunk. `EditorContribution`
  gains a typed `change: "added" | "modified" | "removed"` field, which
  `@knot/vcs` sets on each hunk contribution next to its gutter mark. Native
  code never reads color keys to infer this. The contribution's anchored range
  follows later edits, so native code holds no baseline text and runs no diff
  of its own.
- **Native trims.** Save cleanup stays native and synchronous: with
  `modified`, it trims the lines covered by any `added` or `modified` change
  contribution on the buffer, whichever lifecycle published it. Save All's
  path with no editor (all lines, no cursor exception) applies the same line
  filter.
- **Debounce gap accepted.** Edits from the last 150 ms before a save are not
  diffed yet. Those edits are almost always on the cursor line, which is never
  trimmed anyway.

## Exclusions

- No fallback tracking of lines edited this session for files without a
  baseline: that would be a second mechanism.
- No awaited before-save hooks: they are D115, for formatters.
- The gutter's painting, colors, and hover stay as they are.

## Checkpoints

### 1. Change contributions and the `modified` value ✅

`EditorContribution.change` (`added | modified | removed`) is stored with
buffer contributions and read by `BufferModel::changed_lines`; save cleanup in
`crates/knot-model/src/editor/save_hygiene.rs` trims only those lines when
`files.trimTrailingWhitespace` is `modified`. The default is still `all`.

### 2. `@knot/vcs` marks its hunks, and `modified` becomes the default 🚧

Deliverables: `contributionsOf` in `extensions/@knot/vcs/src/gutter.ts` sets
`change` from the hunk's kind; the default flips to `modified`; docs updated
(`docs/settings.md`, Saving in
`docs/architecture/documents-and-persistence.md`, Gutter in
`docs/architecture/version-control.md`, and the contribution field wherever
the extension-API docs describe `gutter`); a `Release-note:` trailer.

Validation: a TS unit test for `contributionsOf` carrying `change`.
Integration tests in `crates/knot-ext-vcs/tests/vcs/gutter.rs`, using its fake
backend, check that saving a tracked file with trailing whitespace on
unchanged lines trims only the edited lines, that an untracked file is trimmed
fully, and that a file outside any repository is not trimmed.

Review gate: `just check`. In the app, open a tracked file that has trailing
whitespace on some lines, edit a different line and add trailing spaces to it,
move the cursor away, and save: only the edited line loses its whitespace.

**Implementation context:**
- `extensions/@knot/vcs/src/gutter.ts` (`contributionsOf`, `colorOf` already
  derives the kind); its tests under `extensions/@knot/vcs/test/`.
- Save integration through the vcs test harness in
  `crates/knot-ext-vcs/tests/vcs/` (`fake.rs`, `fake.js`, `gutter.rs`).
- Default: `crates/knot-model/src/settings.rs`.

**Model:** Sonnet.
