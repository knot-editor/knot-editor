# Git UI polish

Status: 🚧 in progress. Source: a list of Git UI annoyances (busy state, tree
look, branch per repository, commit target, commit controls, slow detection of
outside commits). See [version control](../architecture/version-control.md)
and [semantic UI](../architecture/semantic-ui.md).

## Outcome

- A running Git operation is visible in the Changes view, not only through
  disabled controls: the repository's row shows a spinner and the operation,
  and Commit reads "Committing…" while a commit (and its hooks) runs, however
  it was started.
- The Changes view always shows the repository header, with its branch and
  ahead/behind counts, and its Staged/Unstaged/… groups as collapsible
  section titles, looking as in the [mock](git-ui-polish-changes-mock.html).
- The commit panel always says where the commit goes ("Commit to knot on
  main"), and lets the user switch repository when the window has several.
- The commit options and button look deliberate.
- A commit made in a terminal shows in Knot promptly, or we know why it does
  not.

## Design

- **Collapsible section titles.** A tree `group` item with a
  `collapsibleState` of `expanded` or `collapsed` draws a chevron and toggles
  on click, and is selectable so Left, Right, and Enter work on it; its
  expansion survives invalidations by row ID like any other row's. A group
  with `none` keeps today's behavior (always open, not selectable), so the
  welcome surface is unchanged.
- **Repository row.** Every repository, a lone one included, has a header
  row; several are collapsible, a lone one is not. Its status text is the
  backend's ref label (`⎇ main ↑1↓2`), so it shares the ref item's source. It
  is the place for the per-repository busy state.
- **Busy.** `@knot/git`'s lock reports every locked operation through the
  existing `vcs.busy({ repository, label })`, not only remote operations.
  `@knot/vcs` feeds that one signal to the ref item (as today), the Changes
  view's repository row (spinner and label), and the commit panel (Commit
  disabled, labeled "Committing…" when the label is the commit). The lock
  stays global; only the label is per repository. No Cancel.
- **Commit target.** A controls row above the message editor: a label "Commit
  to **name** on `branch`", plus a switch button when the window covers
  several repositories, opening the same repository picker Git's menu uses.
  Choosing one sets the panel's chosen repository, as choosing a file does.
  The placeholder no longer names the repository.
- **Commit controls.** Stay checkboxes and a primary button; the look is a
  native styling pass on the `controls` member, driven by screenshots at that
  checkpoint.

## Exclusions

- Committing to several repositories at once (deferred as D280).
- Cancelling a running Git operation.

## Deferred decisions

- The fix for slow detection of outside commits, until checkpoint 6 finds the
  cause.
- The exact controls styling, until the screenshots of checkpoint 5.

## Checkpoints

### 1. Collapsible section titles ✅

Group items honor `collapsibleState`: chevron at the end of the title, click
and keyboard toggling, expansion kept by row ID. Section titles are a
row-height box with a separator line above every title after the first. See
[semantic UI](../architecture/semantic-ui.md) and the
[extension API](../extension-api/ui.md).

### 2. Changes view: repository row and sections ✅

Superseded by 2b for the look.

Deliverables: the repository row is always shown, with the ref label as
status text, refreshed when the ref changes; groups render as collapsible section
titles (`kind: "group"`, expanded by default) with the count and hover
actions. Update `version-control.md`'s Changes view.

Validation: `extensions/@knot/vcs/test/changes.test.ts` for the single-repo
row and its status text; `crates/knot-ext-vcs/tests/vcs/changes.rs` and
`panel.rs` updated for the new row shape.

Review gate: `just check`; open the Changes view on a one-repo and a
two-repo window, collapse Staged, stage a file, and check it stays collapsed.

**Implementation context:** `repositoryItem`, `groupItem`, `loadingItem` in
`extensions/@knot/vcs/src/rows.ts`; the root children and invalidation in
`extensions/@knot/vcs/src/changes.ts`; ref labels from
`extensions/@knot/vcs/src/ref.ts` (invalidate the tree where the ref item is
recomputed).

**Model:** Sonnet.

### Changes view redesign (2b, 2c)

The checkpoint 2 look (uppercase titles, separator lines, tall rows) was
rejected after review in the app; the target is the
[mock](git-ui-polish-changes-mock.html), modelled on Zed, VS Code, and
JetBrains. The user chose its v3 (one repository) and v2 (several):

- A repository header for every repository, one included: bold name and
  chevron at the start, `⎇ branch ↑n↓n` muted in normal weight at the end, on
  a rounded band inset from the panel edges, in its own theme color
  `list.header.background` (set in every bundled theme). Several repositories
  are collapsible and separated by vertical whitespace; a lone one has no
  chevron, its name keeping the chevron's place.
- Section titles bold, in sentence case and normal text color, chevron first,
  the count as a pill that gives way to the hover actions, and no separator
  lines.
- File rows about 26px high, indented under their section; a flat list
  showing the file name with its folder muted beside it as the default
  layout (a file at the root shows no folder), the tree staying behind the
  toggle.
- A per-file-type icon in its own color, the name in plain text color, and
  the status only as the letter at the end, colored. A deleted file's name is
  muted and struck through.

What exists from checkpoint 2: the `header` tree item option (band from the
hover color, room and a line above it), a branch header (`refItem`) for a lone
repository, bold repository name without status color, chevron-first section
titles. The work splits into the native tree (2b) and the extension (2c).

### 2b. Native tree pieces for the redesign 🚧

Deliverables:

- The `header` band moves to a new theme color `list.header.background` (in
  `theme.rs`, `knot.d.ts`, the testing host's key list, and every bundled
  theme, since a test requires each theme to set every key), becomes rounded
  and inset, and its line goes; consecutive headers keep vertical whitespace
  between them.
- An opt-in section title look, `groupStyle: "bold"` on a group: sentence
  case, bold, count pill (its own key, `list.count.background`) hidden on
  hover in favor of the actions, no lines. The welcome surface keeps its
  uppercase titles.
- `decorationColor: "badge"`, a new tree item option: the resource
  decoration's color paints only the badge letter, not the label. Trees
  without it keep tinted names.
- `strikethrough` on `TextStyle`, so a label piece can be struck through.
- Check in the app that `{ file: name }` icons are colored by type; if not,
  agree how before coding. They are: language packages define them with a
  color key.
- Document the options in the [extension API](../extension-api/ui.md) and
  [semantic UI](../architecture/semantic-ui.md).

Validation: native tests for the section title look, `decorationColor`,
`strikethrough`, and the theme key; existing tree style tests adjusted.

Review gate: `just check`; Try: commands in `post-init.js` showing a demo tree
with headers, both section title looks, a badge-only decorated row, and a
struck-through label.

**Model:** Opus — visual design in the tree widget.

### 2c. Changes view on the new tree pieces

Deliverables: a lone repository uses `repositoryItem` with
`collapsibleState: "none"`, and `refItem` goes; the ref label gains `⎇`;
groups opt into the new title look; file rows set `decorationColor: "badge"`,
and deleted ones a muted struck-through label; the default layout becomes
`list`, with the folder as `description` rather than `detail`. Update
`version-control.md`'s Changes view.

Validation: `@knot/vcs` unit tests for the lone and several-repository
headers and the list rows (description, decoration option, deleted label);
`changes.rs` and `panel.rs` updated.

Review gate: `just check`; screenshot of the Changes view in a one-repo and a
two-repo window compared with the mock.

**Model:** Sonnet.

### 3. Busy state for every Git operation

Deliverables: `exclusive` in `@knot/git` takes the repository and a label and
reports `vcs.busy` for the operation's duration ("Committing…", "Staging…",
"Checking out…", …), cleared in `finally`; the remote operations' own busy
wrapper folds into it. `@knot/vcs` shows the label and a spinner on the
repository row, and the commit panel renders Commit disabled as
"Committing…" while its repository commits. Update the Busy and Changes view
sections of `version-control.md`.

Validation: `@knot/vcs` unit tests for the row and panel under a busy label;
`crates/knot-ext-vcs/tests/vcs/commit.rs` with a slow `pre-commit` hook,
asserting the row's busy state and the button's label while it runs and their
clearing after.

Review gate: `just check`; add a `sleep 5` pre-commit hook to a scratch
repository and commit from the palette: the row and Commit show the running
state.

**Implementation context:** `extensions/@knot/git/src/lock.ts` and its
callers (`actions.ts`, `commit.ts`, `branches.ts`, `stash.ts`, `hunks.ts`,
`remotes.ts`'s `busy`); the `busy` handler in
`extensions/@knot/vcs/src/extension.ts` and `refs.busy` in `ref.ts`; panel
layout in `extensions/@knot/vcs/src/commit.ts` (`layoutOf`).

**Model:** Sonnet.

### 4. Commit target header

Deliverables: a controls row above the message editor naming the repository
and branch, with a switch button when several repositories cover the window
(the picker lists them as Git's menu does); the choice updates the panel and
re-renders on ref changes; the placeholder drops the name. Update the Commit
panel section.

Validation: `extensions/@knot/vcs/test/commit.test.ts` for the header text,
the switch's presence, and switching; `panel.rs` for the layout in the
product.

Review gate: `just check`; in a two-repo window, switch the target from the
header and commit to each.

**Implementation context:** `layoutOf`, `targetOf`, and `chosen` in
`extensions/@knot/vcs/src/commit.ts`; the repository picker rows mirror
`repositoryRows` in `extensions/@knot/git/src/operation.ts`, built in
`@knot/vcs` from its own ref labels; `controls` `label` items as in
`extensions/@knot/diff/src/extension.ts`.

**Model:** Sonnet.

### 5. Commit controls styling

Deliverables: a native styling pass on the `controls` member's checkboxes and
buttons (sizes, spacing, alignment, primary button), from screenshots the
user shares at the start of the checkpoint. Agree the target look before
coding.

Validation: existing controls tests stay green; adjust style unit tests where
sizes are asserted.

Review gate: `just check`; screenshot comparison of the commit panel, the
diff headers, and the welcome surface.

**Implementation context:** the controls member's rendering in the
composite view under `src/app` (find its `Checkbox`/`Button` construction
from the `controls` layout type) and the gpui-component widgets it uses.

**Model:** Sonnet.

### 6. Investigate slow detection of outside commits

Deliverables: timestamps in the Version Control output (debug-level lines)
for a watch batch arriving in `@knot/git`, `changed` being called, and the
status and ref landing in `@knot/vcs`; a `watch.rs` test committing from
outside while a status pull is in flight, and one committing with a hook that
edits files. Report the cause and add the fix as a new checkpoint.

Validation: the new `watch.rs` tests, which pass once the fix lands.

Review gate: `just check`; the user commits from a terminal with the output
open and reads the timings.

**Implementation context:** `extensions/@knot/git/src/watch.ts` (`matters`,
the listeners, watches ending when the git dir vanishes); pull coalescing in
`extensions/@knot/vcs/src/status.ts` and `extension.ts`'s `changed`; the
native watcher's coalescing in `crates/knot-model/src/watch.rs`.

**Model:** Opus — races between watcher batches, coalesced pulls, and
lifecycle.
