# Git forks per action

Measured for D287 checkpoint 5 with the `vcs.debug` setting on: `@knot/git`
traces each `git` it forks (arguments, duration) and a tally once git has been
quiet for a second. Source: `extensions/@knot/git/src/git.ts`.

## Small repository (one commit, one modified file)

Debug build, each fork 7–17 ms.

| Action | Forks | Breakdown |
| --- | --- | --- |
| Open the repository | 21 | `symbolic-ref`×8, `rev-list`×8, `rev-parse`×2, `config`×1, `ls-files`×1, `status`×1 |
| Edit a file from outside | 7 | `symbolic-ref`×3, `rev-list`×3, `status`×1 |
| Quiet follow-up, no watch batch logged | 6 | `symbolic-ref`×3, `rev-list`×3 |

## After checkpoint 6 (ref from the status fork)

Same small repository, counted from the `knot::process` spawn lines in
`knot.log`, with the app driven by AppleScript.

| Action | Forks | Breakdown |
| --- | --- | --- |
| Open the repository | 5 | `rev-parse`×2, `config`×1, `ls-files`×1, `status`×1 |
| Edit a file from outside | 1 | `status`×1 |
| Quiet follow-up | 0 | |

## Findings before checkpoint 6

- `status` runs once per refresh, as expected. It is the fork that costs about
  3 s on the work repository, so its rate matters most there.
- `symbolic-ref --short -q HEAD` and `rev-list --left-right --count
  '@{u}...HEAD'` run two to three times per refresh and eight times on open,
  with identical arguments. Several callers ask for the ref at once and none
  shares the answer.
- A refresh of the ref alone (no `status`) happens without a working-tree
  batch, so something else triggers it.
- `baseline` and `headPath` were not exercised: no gutter or diff was opened.

## Open

Numbers on the work repository (the `status` rate and duration, `baseline`
forks per opened file) are still to come from the review gate. Likely fixes:
share one in-flight ref read per repository, and find what triggers the ref-only
refresh.
