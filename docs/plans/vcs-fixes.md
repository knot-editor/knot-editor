# Version control fixes

Three problems with the Git integration ([version control](../architecture/version-control.md)):

1. A staged rename (`git mv`) diffs against an empty baseline, because the new
   path is not in HEAD.
2. Switching a file diff's base (Compare with Staged) leaves the old hidden
   runs in place, which no longer match the new hunks.
3. While a Git operation runs, the user can start others on the same
   repository (such as Stage on a file while Stage All on its group runs).

Checkpoints 1 and 2 can ship now. Checkpoint 3 waits on
[D250](../roadmap.md) (command availability).

## Design

- **Renames.** When HEAD lacks a path, `@knot/git` looks for the path's rename
  origin in `git status --porcelain=v2` (the `2 ` entry's original path) and
  reads `HEAD:<origin>`. The baseline (and so the gutter, the popup, and the
  file diff) and Stage and Unstage Hunk all use the result. A rename that is not
  staged looks like a delete plus an untracked file to Git and stays that way.
- **Base switch refolds.** The `diff` contract's `setText` gets an option asking
  for a fresh collapse. `@knot/vcs` passes it only when switching base. After
  the comparison that follows, the diff package collapses unchanged runs afresh
  if the tab had any hidden run. A tab the user fully expanded stays expanded.
  Every other `setText`, such as a refresh after staging, keeps the rule that a
  comparison never refolds.
- **Busy blocking (on D250).** `@knot/git` runs every operation that changes a
  repository under one lock: stage, unstage, discard, the hunk actions,
  commit, branch operations, stash, fetch, pull, and push. While the lock is
  held it sets a `git.busy` context key, and those commands' condition
  requires it to be false. D250 then makes the palette and keymaps skip them,
  and renders the Changes tree's actions, the diff toolbar's and hunk popup's
  Git buttons, and Commit as disabled. The key does not say which
  repository is busy, so in a window with several repositories an operation
  blocks Git in all of them. That is accepted. The lock still refuses a
  command that gets through, such as one already dispatched, with a
  "Git is busy" notice.

Excluded: detecting renames that are not staged; queuing operations.

## Checkpoint 1: Staged renames ✅

Done: a staged rename's baseline is its origin's HEAD text (see
[version control](../architecture/version-control.md)).

- Deliverable: a staged rename's gutter, hunk popup, and file diff compare
  against the old path's HEAD text, and Stage or Unstage Hunk work on it.
- Implementation context: `extensions/@knot/git/src/baseline.ts` (`baseline`
  reads `HEAD:${path}`, and falls back to an empty "added" baseline);
  `extensions/@knot/git/src/staging.ts:57` reads HEAD the same way. Add one
  helper that maps a path to its HEAD path through the `2 ` entries, parsing
  as `parseStatus` and `parseGroups` do in `extensions/@knot/git/src/status.ts`,
  and use it in both places.
- Validation: a parser unit test in `extensions/@knot/git/test`; a product test
  in `crates/knot-ext-vcs/tests/vcs/git.rs` and `staging.rs` that does a `git mv`
  plus an edit, checks that the gutter shows only the edit, and stages a hunk.
- Review gate: `git mv` a file in a scratch repository, edit it, and look at
  the gutter, Show Hunk, and the Changes view's diff.

## Checkpoint 2: Refold on base switch 🚧

- Deliverable: Compare with Staged, toggled on a collapsed diff, hides the
  unchanged runs of the new comparison.
- Implementation context: `extensions/@knot/diff/src/contract.ts` (`setText`
  schema), `extensions/@knot/diff/src/extension.ts` (`setText` at the
  `diffs.serve` call, `collapse`/`collapseNow`, the comparison loop `run`
  behind `kick`). Record a pending refold on the `Open` diff and run `collapse`
  after the next comparison when the tab was `collapsed`.
  `extensions/@knot/vcs/src/filediff.ts` `update` passes the option only when
  `base` differs from `shown.base`. Update the diff package section of
  `docs/architecture/version-control.md`.
- Validation: a product test in `crates/knot-ext-vcs/tests/vcs/diffhunks.rs` (or
  `compare.rs`) where the HEAD and index hunks lie in different places, which
  checks the hidden folds after the toggle and that a staging refresh keeps
  a fold the user expanded.
- Review gate: open a long file's diff with a staged hunk and an unstaged one
  far apart, toggle Compare with Staged, and check the hidden lines.

## Checkpoint 3: Block Git while busy (after D250)

- Deliverable: while a Git operation runs, every other Git operation in the
  window is disabled in the Changes tree, diff toolbar, hunk popup, commit
  panel, palette, and keys.
- Implementation context: the per-repository lock wraps `run` and `act` in
  `extensions/@knot/git/src/actions.ts`, `perform` in `operation.ts`, the hunk
  commands in `staging.ts`, `commit.ts`, `branches.ts`, `stash.ts`, and
  `remotes.ts`, which keeps its `busy` label on the ref item. Set the
  `git.busy` context key and declare the conditions with whatever API D250
  delivers. Update `docs/architecture/version-control.md` (Git actions).
- Validation: a product test in `crates/knot-ext-vcs/tests/vcs/staging.rs`
  that holds an operation open, for example with a hook or a slow fetch remote,
  and checks that a second action is disabled and refused.
- Review gate: run Stage All on a large group and try Stage on a file, Commit,
  and a hunk's Stage while it runs.
