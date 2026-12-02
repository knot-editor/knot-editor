# Git staging UX

Stage or unstage a whole file from the palette, and let a file's diff compare
the working copy against either the last commit or the staged text, with an
Ignore Whitespace toggle beside it.

Context: [version control](../architecture/version-control.md).

## Design

- **Stage File / Unstage File** (`vcs.stageFile`, `vcs.unstageFile`) live in
  `@knot/vcs` and act on the focused editor's file, like `vcs.discardFile`.
  They call new contract methods `stage({ repository, path, text })` and
  `unstage({ repository, path })`. Git writes `text`, the buffer's, to the index
  with `hash-object` and `update-index`, so a dirty document stages what it shows,
  as Stage Hunk does. Stage is available when the buffer differs from the
  staged text or the file is untracked; Unstage when the staged text differs
  from the baseline.
- **Ignore Whitespace** belongs to `@knot/diff`: a `diff.ignoreWhitespace`
  setting (default off) picks how a tab opens, and a pressed/unpressed toolbar
  button switches that tab only. It passes `ignoreWhitespace` to `diff()`, so it
  works in every diff.
- **Diff base**: a file's diff compares against `head` (the baseline, staged
  hunks dimmed) or `index` (the staged text, nothing dimmed). The
  `vcs.diff.base` setting picks it, and `vcs.showChanges` and
  `vcs.showFileChanges` take an optional `base` argument that overrides the
  setting. A request with a different base on the open tab switches it. A
  "Compare with Staged" toolbar button, pressed for `index`, switches the open
  tab without writing the setting. The original side's label becomes "Staged".
- `vcs.showChanges` is renamed "Show Diff" (keeping Cmd+D), and so is the hunk
  popup's button.
- `@knot/diff` opener actions gain `toggled` and `placement: "end"`; end actions
  sit after the spacer, before Ignore Whitespace and the layout switch.
  `setText` takes an optional `label` for the side.
- Against `index`, the diff's hunk toolbar follows the index → buffer hunks: no
  badge and no Unstage, Stage Hunk as today, and Discard Hunk restores the
  index's lines.

Excluded: rendering whitespace characters in editors; diffs between HEAD and
the index.

## Checkpoints

### 1. Stage and unstage a file

Implementation context: `extensions/@knot/vcs/src/contract.ts` (add the
methods beside `discard`), `extension.ts` (mirror `discardFile` and its
registration; availability from the follow's `baseline` and `staged`),
`extensions/@knot/git/src/main.ts` serving the contract, `staging.ts`
(`writeIndex`) and `actions.ts` (`unstage`). Tests: `extensions/@knot/vcs/test/extension.test.ts`,
`crates/knot-ext-vcs/tests/vcs/git.rs`.

Review gate: run both commands from the palette on clean, dirty, staged, and
untracked files.

### 2. Ignore Whitespace

Implementation context: `extensions/@knot/diff/src/extension.ts` (setting
beside `diff.layout`, a per-tab flag in `Open`, a command like
`toggleLayout`, every `diff()` call), `toolbar.ts` (button after the spacer).
Tests: `extensions/@knot/diff/test/toolbar.test.ts`,
`crates/knot-ext-vcs/tests/vcs/diff.rs`.

Review gate: toggle it on a diff with whitespace-only changes.

### 3. Diff base

Implementation context: `extensions/@knot/diff/src/contract.ts` and
`toolbar.ts` (`toggled`, `placement`, `setText` label);
`extensions/@knot/vcs/src/filediff.ts` (a base per open diff, `sidesOf`,
`actionsOf`, refresh), `changes.ts` (`showFileChanges` argument, setting),
`extension.ts` (`showChanges` argument and rename, the diff toolbar's hunks and
`discardHunk` against the tab's base). Tests: `extensions/@knot/vcs/test`,
`crates/knot-ext-vcs/tests/vcs/diff.rs` and `diffhunks.rs`.

Review gate: switch a partly staged file's diff between bases, stage and discard
hunks against Staged.
