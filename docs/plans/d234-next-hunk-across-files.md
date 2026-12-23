# Next hunk across files (D234)

Status: 🚧 approved, not started. Source: D234 in the [roadmap](../roadmap.md).
Current behavior: [version control](../architecture/version-control.md).

## Outcome

In a diff opened from the Changes view, or from a commit's files in the log,
Next Difference at the last hunk offers the next file, and a second press opens
it at its first hunk. Previous Difference does the same backwards, landing on
the last hunk. A whole set of changes can be reviewed with one key.

## Design

**Two presses.** At the last hunk, the first press leaves the caret and shows
"Last difference. Press again for foo.rs". The second press in the same
direction opens that file. Moving the caret, editing, or pressing the other
direction forgets the first press. A diff left with no hunks does the same.
Where no file follows, the message is "Last difference in the last file" and
the caret stays. Previous mirrors all of this.

**Where the diff was opened decides**, as in IntelliJ:

- a row of the Changes view or of a commit's files: it steps across files;
- Show Diff in an editor, a file history, Compare with Saved: it stays in its
  file and wraps, as today.

A file has one diff tab, so the latest way it was opened decides.

**The next file.** Stepping stays in the group the diff was opened from, in the
order the view shows it, list or tree. The current file keeps its place in that
order after it leaves the group, so staging while reviewing does not lose the
position. It stops at the ends of the group. A file with no text diff and an
untracked folder listed as one entry are skipped. A skipped file may still be
the one the message named, since only opening it tells.

**Landing.** The next diff takes the focus and opens as a preview tab, or its
open tab is shown. Its row is selected in the tree it came from.

**Contract.** `@knot/diff` knows nothing of file lists, and `@knot/vcs` finds
no hunks for this:

- `open` takes `steps: { previous?, next? }`, each `{ label, command,
  arguments }`, and `setSteps` replaces or removes them. Without `steps` a diff
  wraps; with `steps` but no `next`, it is at the last file.
- `open` and `activate` take `start: "firstHunk" | "lastHunk"`.

**Hunk toolbar.** Previous and Next Hunk in the toolbar inside a file's diff
run the diff's own commands, so they step too. The caret move after Stage Hunk
stays in the file.

## Exclusions

- Stepping between groups, repositories, or the commits of a file history.
- A setting to jump on the first press or to turn stepping off.
- Separate Next File and Previous File commands.
- One tab with every file: D232.

## Checkpoints

### 1. Steps in the diff package

- `steps`, `setSteps`, and `start` in the `diff` contract.
- The two-press behavior and its messages in Next and Previous Difference.

**Implementation context:** `extensions/@knot/diff/src/contract.ts` for the
schema, mirroring `actions` and `setActions`. In `hunks.ts`, `targetLine` needs
a way to report the end instead of wrapping. In `extension.ts`, `go` holds the
behavior, the `Open` record gets the steps and the pending direction, the
parts' `selection` listeners and `schedule` clear it, and `openDiff` and the
served `activate` place the caret, sharing the code that handles `line`. The
messages use `workbench.showMessage`. Update the commands' descriptions, which
say they wrap.

**Tests:** `extensions/@knot/diff/test/hunks.test.ts` for the ends;
`crates/knot-ext-vcs/tests/vcs/compare.rs` for wrapping without steps, the
first and second press, forgetting the first, no next file, no hunks, and
`start` on open and activate.

**Review gate:** `just check`, and a read of the contract. Nothing visible
changes yet.

**Model:** Sonnet.

### 2. Stepping through the Changes view

- The order of a group's files, and the neighbour of a file that may have left it.
- Diffs opened from a Changes row get steps, refreshed with each snapshot and
  when the view's layout changes; Show Diff removes them.
- A command that opens the neighbour, skipping files with no diff, and selects
  its row.
- The hunk toolbar's buttons in a diff.

**Implementation context:** in `extensions/@knot/vcs/src/rows.ts`, a pure
`fileOrder(repository, group, layout)` sharing the comparisons of
`listChildren` and `folderChildren`; the neighbour is found by ordering the
group with the current file added. In `filediff.ts`, `ShowRequest` and `Open`
get the group and `start`; `update` sends steps beside `setActions`. In
`changes.ts`, `requestOf` reads the `group` that rows already pass in
`changesArguments`; register `vcs.stepFileChanges` (`palette: false`) beside
`TOGGLE_DIFF_BASE`, computing the neighbour when it runs. Select the row with
`view.reveal(idPath, window)`; the path starts at the group for one repository,
at the repository for several, and in the tree layout names folders as compacted
by `folderItem`. In `extension.ts`, `toolbarOf` takes the diff's commands for
the toolbars of `fileDiffs.views()`; `stageHunk` keeps `go("next")`.

**Tests:** `extensions/@knot/vcs/test/changes.test.ts` for both layouts' order,
a file staged out of its group, the ends of a group, a skipped file, a preview
tab, the selected row, Show Diff removing steps, and a layout change;
`crates/knot-ext-vcs/tests/vcs/diffhunks.rs` for one walk across two files and
for the toolbar buttons.

**Review gate:** `just check`, then in the running app, with three changed
files: walk forward and back with Alt+F5 and Alt+Shift+F5, stage a file midway
and go on, and check that Show Diff from an editor wraps.

**Model:** Sonnet.

### 3. Stepping through a commit's files

- Diffs opened from a commit's files get steps in the order the log shows them;
  ones opened from a file history do not.
- The architecture and decisions are updated, and this plan and D234 removed.

**Implementation context:** `extensions/@knot/vcs/src/commitdiff.ts` gets steps
and `start` as `filediff.ts` did. Rows of a commit's files come from `fileItem`
in `rows.ts` and history rows from `log.ts`, both running
`SHOW_COMMIT_CHANGES`: `fileItem` adds an explicit argument asking for steps.
The files come from the backend's `commitDetails`, ordered by `fileOrder`.
Binary files are the skipped ones. Select the row with `fileTree.reveal`, keyed
by `filesKey(tab)`, only where that commit's details are still shown. Update
"Changes view", "Log", and "The diff package" in
`docs/architecture/version-control.md`, and record the two presses, the group
order, and the opener deciding in `docs/decisions/bundled-packages.md`.

**Tests:** `extensions/@knot/vcs/test/log.test.ts` for the order, a binary file
skipped, a renamed and a deleted file, the selected row, and a history diff
without steps.

**Review gate:** `just check`, then in the running app walk a commit with
several files from the log, and check that a file history's diff wraps.

**Model:** Sonnet.
