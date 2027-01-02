# Version control

Part of the [architecture](../architecture.md). [Decisions](../decisions.md)
records rationale ([backends](../decisions/bundled-packages.md#version-control-backends),
[Git baseline](../decisions/bundled-packages.md#git-baseline),
[status](../decisions/bundled-packages.md#version-control-status),
[log](../decisions/bundled-packages.md#version-control-log)). The contracts
are described in [packages](../extension-api/packages.md#contracts-knot-defines).

Version control is two bundled packages in the `knot-ext-vcs` crate. `@knot/vcs`
is backend-agnostic and owns the change gutter, navigation, file status, the
current ref, the changes view, and the log; a backend such as `@knot/git` only answers questions about
repositories. Several backends can be
active at once.

## Repositories

Each backend is asked for the repositories covering every window's roots: the
one containing a root and those nested below it. A document under none of them
is looked up from its own directory, as if it were a root, and the answer is
cached per directory. When several repositories contain a file, whichever
backend serves them, the deepest root wins. Repositories are found again when a
backend registers or is withdrawn, when a window opens or its roots change, and
when a backend reports `repositoriesChanged`. A backend's `changed` does not
search again, since a search can take seconds in a large repository.

A backend passes `vcs.register` its ID and its functions, and holds the
disposable it gets back. Disposing that withdraws the backend, with its marks,
file status, and rows; the host does it [when the backend's package
stops](extension-host.md). Diff tabs stay open, so they survive a restart of the
backend. Of two registrations with one ID the later is used.

## Gutter

`@knot/vcs` follows every open document with a file through `documents.track`.
A backend supplies a baseline, which is text or none, and optionally the
staged text between it and the working file; a file with no baseline
(untracked, ignored, or binary) has no gutter. Both are cached per document and
fetched again when the backend reports a change, when the document's file
changes, and when the document goes from dirty to clean.

Edits rediff the buffer against the cached baseline after a fixed 150 ms
debounce, using the extension API's `diff`. Each hunk becomes one contribution:
a `diff.added` bar for an insertion, a `diff.modified` bar for a replacement,
and a `diff.removed` wedge for a removal. The contributions are replaced at the
revision that was diffed, and a diff an edit raced is repeated. Each
carries a typed `change` (`added`, `modified`, `removed`) that native save
cleanup reads to trim only changed lines. A click on a
mark runs `vcs.showHunk`, and hovering it shows a summary such as "2 lines
added", "3 lines changed", or "1 line removed", with ", staged" for a staged
hunk.

A hunk is staged when the staged text, diffed against the buffer the same way,
has no hunk overlapping the hunk's new lines (or touching a removal's boundary),
that is the buffer equals the staged text there; a partly staged hunk counts
as unstaged. Staged hunks paint with the dimmer `diff.added.staged`,
`diff.modified.staged`, and `diff.removed.staged`, which [`@knot/diff`](#the-diff-package) defines.

## Blame

A backend's `blame({ repository, file })` answers the baseline file's
lines as runs `{ start, end, commit }` (0-based, `end` exclusive) and the
commits `{ id, author, email, date, summary, message }`, with `date` in epoch
milliseconds, or null with no baseline. `@knot/vcs` caches it per document and
drops it when the baseline is fetched again. A pure mapping carries each
baseline line to its buffer line through the hunks the gutter already holds:
lines outside hunks keep their commit and lines inside are uncommitted, so
edits run no `git`. Blame shows HEAD only.

The line with the caret shows `Author, 3 months ago • summary` as end-of-line
virtual text after a fixed 250 ms rest, or "Not committed yet", with the full
hash, author, date, and message on hover. The `vcs.blame.currentLine` setting
turns it off, and Show Inline Blame shows it once regardless.

`vcs.toggleBlame` (Toggle Blame, also in the editor context menu) fills the
[annotation lane](semantic-ui.md#editor-annotations) of the focused editor with
one entry per run of lines from one commit, `<short hash> Author, date`, and
the same hover, until it is toggled off. It refills 100 ms after an edit and
when the baseline is fetched again. Commits are bucketed into
`vcs.blame.age1` (newest) to `vcs.blame.age5` by their date's position between
the file's newest and oldest commit, so a young and an old file both use the
whole range; uncommitted runs take `vcs.blame.uncommitted`. The keys are
translucent shades of one accent that `@knot/vcs` defines per theme kind.

## Log and refs

A backend's `refs(repository)` answers the branches, remote branches, and tags
with the commit each names, and HEAD. `log(query)` answers a page of commits
with their parents, newest first, from one ref or all, optionally limited to a
file across its renames or by message or author, and an opaque cursor for the
next page. `commitDetails` answers a commit's full message and the files that
differ from its first parent, and `textAt` a file's text in a commit. The
[contract](../../extensions/@knot/vcs/src/contract.ts) describes them.

The `vcs.log` layout tool window, titled Log, sits at `bottomLeft`, hidden at
first; `vcs.showLog` shows it. Each window's log lists one repository, the first
covering the window unless its dropdown picked another, and all branches or the
one its dropdown picked. The embedded `vcs.log.tree` holds a row per commit with
its [graph](semantic-ui.md#extension-trees), refs, author, and date, and loads
the next page as the end of the rows comes near.

A pure function in `lanes.ts` lays the commits out in lanes, carrying its state
from page to page, so the graph does not depend on the page size. It drops the
commits a page repeats, and draws no line from a child to a parent listed before
it.

The log has at most one filter, which its header names: a text in the message or
an author. The Filter button asks for it (`author:name` is an author), and Clear
Filter removes it. The branch stays a separate choice. A filtered list has no
graph.

`vcs.showFileHistory` (Show File History), in the palette and the menus of
editors, file tabs, and file rows, opens a tab named after the file, or shows
the one open for it. It lists the commits that changed the file across its
renames, in the file's repository even when that covers no root, without a
graph. Each tab has its own branch, selection, and details. A history starts on
the current branch, or on a detached HEAD's commit, stays on it when another is
checked out, and can list any single branch but not all of them. The first tab, Log,
has no close button, and the strip shows only while a history is open. Histories
are not restored after a restart. Each of their commits names the file as it was
then, and a click on the commit opens that file's diff, as one in the details
pane does. The diff also follows a selection moved with the keyboard, once it
rests as the details do, and leaves the focus in the list.

A backend's `changed` also fires on every index write, so a tab asks for the
refs again and loads its commits again only when they differ, as many as were
loaded. A tab that is not shown, or whose window hides the log, makes neither
call: it notes that a change was reported, and refreshes once when it is shown
again.

A resizable pane at the right shows the selected commit: its files in the
embedded `vcs.log.files` tree, over a selectable label with its
subject, author, date, short hash, and body. The body's hard-wrapped lines are
joined (`message.ts`). The label's part of the pane keeps the height the user
gave it, whatever the commit, and scrolls. The pane asks for the details once the selection has rested for
150 ms and drops an answer that a newer selection overtook. The files use the
rows and the layout settings of the [Changes view](#changes-view), with a
`decoration` of their own for what the commit did to them, made by the function
that decorates [file status](#file-status).

A file opens its diff against the commit's first parent, or against an empty
text for a root commit, through [`@knot/diff`](#the-diff-package)
(`commitdiff.ts`). A click previews it and leaves the focus in the list;
double-click or Enter keeps the tab and focuses it. Each commit and file has at
most one tab. Both sides are read-only snapshots, in the languages
`languages.forFile` gives their names. A binary file shows a message instead.
A diff opened from a commit's files [steps](#stepping-across-files) through
them; one opened from a file's history stays in its file.

## Hunk popup

`vcs.showHunk` (Show Hunk) opens an [editor zone](editor-and-languages.md#editor-zones)
for the hunk of the clicked mark, or of the caret's line from the palette; it
has no default key and is unavailable when the caret is on no hunk. Run on the
hunk that is already open, it closes the zone. The zone has the ID `vcs.hunk`
and shows the hunk's baseline lines in a read-only buffer without a gutter, in
the document's language, banded `diff.removed.background`; the current lines
stay in the editor. It sits above the hunk's first current line (a removal above
the line that followed it, or below the last line for a removal at the end of
the file), with a gutter strip in the hunk's mark color. An insertion has no
baseline lines, so its zone is only the toolbar and has no strip. In a
replacement, the changed words get `diff.removed.inline` on the baseline lines
and `diff.added.inline` (`.staged` for a staged hunk) on the current ones, set
when the popup opens or moves and cleared when it closes. A deletion's wedge is clickable within half a row
of the boundary it points at.

The toolbar has Previous Hunk, Next Hunk, the backend's buttons (below), Discard Hunk, Show Diff
(`vcs.showChanges` at the hunk's line), and Copy Hunk, which an insertion omits.
`vcs.discardHunk` replaces the hunk's current lines with its baseline lines in
one edit at the diffed revision, one undo step, restoring a missing final
newline exactly. `vcs.copyHunk` copies the baseline lines. Both work from the
palette on the hunk at the caret.

A backend adds buttons through `hunkActions(repository)`: each names one of its
commands, an icon, and the hunk states (`staged`, `unstaged`) it applies to, and
the popup shows those that match its hunk, after Next Hunk. A staged hunk's popup
leads with a "Staged" (green) or "Unstaged" (muted) badge, a toolbar label that runs nothing. The command runs in
the editor with `{ repository, file, line }`, the hunk's first current line (the
boundary line for a removal).

A document has one popup. Opening it on another hunk updates it in place, and
[navigation](#navigation) moves it while it is open. Escape closes it, in the
zone or from the text through `vcs.closeHunk` (bound while the zone's key
context is held), and `@knot/vcs` closes it on an
edit of the document, when the baseline is fetched again or goes away, and when
the document closes, rather than following a hunk that may have moved. When the
baseline is fetched again, as after staging, the popup stays on the same hunk if
the new diff still has it, and closes otherwise. A popup replaces its zone in
place when the new hunk has baseline lines as the old one did (or neither has),
and closes and opens it otherwise.

## File status

`@knot/vcs` keeps the set of *known repositories*: every backend's repositories
covering every window's root, plus those found for followed documents outside
any root. The set is rebuilt when repositories are found again. For each, it
pulls the backend's `status`, whose `files` are a snapshot of the files that
differ from the baseline (its `groups` feed the [changes view](#changes-view)); a file not listed is unchanged and ignored files are never listed. A
repository that leaves the set loses its decorations. Where repositories nest, a
file belongs to the deepest one, so an outer repository's entries inside a
nested one are dropped.

One decoration source paints the snapshots, updated with only the URIs that
changed. A file shows its status as a color, a letter badge, and a tooltip
(`vcs.added` A, `vcs.modified` M, `vcs.deleted` D, `vcs.renamed` R,
`vcs.untracked` U, `vcs.conflicted` C); tabs show the color and tooltip only.
`@knot/vcs` defines the `vcs.*` color keys, three of them following `diff.*`.
Each folder from a change up to the repository root takes the color of its most
important change, in the order conflicted, deleted, modified, renamed, added,
untracked. `@knot/vcs` sets these folder colors itself, because colors that
propagate from one source onto the same folder have no defined order.

Commit, checkout, pull, push, and stash first run `file.save-all` and stop with
an error notice when it fails, so repository actions always see saved files.
Discard does not, and staging already stages editor text; background status
runs never save.

Status reflects files on disk only; unsaved edits show in the gutter. Pulls are
coalesced per repository: one in flight and at most one more queued. A backend
reports `changed` when baselines and status may differ, and `statusChanged`
when only the working tree did, which pulls status alone. `changed` resolves
once the repository's status, which carries its ref, has been pulled again and handed to the
changes view, the status decorations, and the ref item. The gutter marks and
the hunk popup follow right after, since the popup is open while the hunk
action that waits on `changed` runs.

## Changes view

The `vcs.changes` layout tool window, titled Changes, sits at `leftTop` after the
Explorer. It holds the embedded `vcs.changes.tree` over the [commit panel](#commit-panel),
and its toolbar toggles the layout and opens the output. The tree covers the known repositories that cover the window's roots. Each
repository is a `header` row named after its root, with the backend's ref label
as status text (`⎇ main ↑1↓2`), refreshed when the ref changes. One repository's
header does not collapse and sits over its groups; several are expanded rows
holding theirs. Groups are collapsible section titles in the `bold` group style. A window with none shows a "No repository" row. Each new status snapshot invalidates the view, and row IDs (repository,
group, path) are stable, so selection and expansion survive.

While one of several repositories' status is being pulled, its row shows the
running spinner (`loading`); a single repository with no snapshot yet shows
a "Loading changes…" row instead, so a slow repository does not look empty.
While a backend reports an operation on a repository through `vcs.busy`, its
row shows the spinner and the operation's label ("Committing…") in place of
the ref.

The backend's `status` answer is `{ files, groups }`. `groups` are ordered
`{ id, label, files, actions }`, with `files` as file URIs; a file can be in
several groups, and order and membership are the backend's. The view lists only
non-empty groups, with the file count as status text. In list layout, the
default, a file's directory below the repository is its description. In tree
layout, files sit in folder rows shaped like the explorer's, expanded by
default, and a chain of folders that each hold only one changed folder is one
row for the deepest folder, labelled with the joined path
(`vcs.changes.compactFolders`). The header button toggles `vcs.changes.layout`
(`list` or `tree`). File rows carry `resource`, so they drag into the editor and
take the [status decorations](#file-status), colored on the badge alone
(`decorationColor: "badge"`); a file whose status is deleted has its name muted
and struck through. The view sets no status of its own. An untracked folder that Git lists as one entry is
a row with no children.

An action is `{ label, icon?, command, on, menuOnly?, showOnHover? }`: `command`
is one of the backend's own commands and `on` lists the rows it appears on
(`group`, `folder`, `file`). The view runs it with `{ repository, group, path }`,
where `path` is the file, the folder, or the repository root for a header. The
backend decides what it means and asks for any confirmation itself. A row's menu
lists the backend's actions, then Show Diff (files) and Open File, then the
[native file commands](commands.md#file-commands).

A click on a file runs `vcs.showFileChanges` as a preview diff that leaves the focus in
the tree, so speed search keeps working, and double-click or Enter as a regular one that
takes the focus. Whichever group lists the file, it opens the one diff the file has,
HEAD against the working file's document (editable, loaded without a tab of its own),
with staged hunks dimmed through the diff's `staged` text; Show Diff
shares that tab (see [Diff base](#diff-base)). A deleted file has an empty read-only modified side and an
untracked one an empty "Empty" original. A second request shows the open tab,
keeping it for double-click or Enter. When the repository's status is pulled again,
the original and staged texts are replaced in place, so staging never closes or moves
the tab; it closes only when the file has no diff left.

### Stepping across files

A diff opened from a row of the Changes view or of a commit's files gets
[steps](#the-diff-package) to the files around it, and one opened any other way
gets none and wraps. A file, or a commit and file, has one diff tab, so the
latest way it was opened decides.

The steps stay in the row's group, or in the commit, in the order the layout
shows its files (`filesBeyond` in `rows.ts`), and follow a change of layout. A
file that left its group, as by staging, keeps its place in that order. A step
runs `vcs.stepFileChanges` or `vcs.log.stepFileChanges`, which opens the nearest
file that has a text diff as a focused preview tab, or shows its open tab, and
selects its row where the view still lists it. An untracked folder listed as
one entry is left out. A file without a text diff is found only by opening it,
so the diff's message can name one that the step then skips.

`vcs.discardFile` (Discard File) works from the palette on the focused editor's
file. It confirms, saying that unsaved edits will be lost when the document is
dirty, calls the backend's `discard({ repository, path })`, which restores the
path to its baseline on disk, and reloads the document from disk with no Reload or
Keep prompt after it.

## Commit panel

`@knot/vcs` lays the Changes tool window out per window as the tree, then,
with no lines between them, a header, a framed message editor, and a row of
controls: the backend's options as checkboxes, then Commit. The panel commits one repository, the one last chosen in the
window, or else the first covering the window. The header says where the commit
goes, "Commit to **name** on `ref`" with the backend's ref label, refreshed when
the ref changes, and has a button for the message history. With several
repositories it also has a dropdown of them, each with
its ref label, running `vcs.commit.chooseRepository` with the choice, which
picks the repository as choosing a file in the tree does; from the palette the
command asks with a picker. Each repository has one draft, an extension buffer
persisted under a key of the repository and cleared after a commit. Commit is
disabled while the draft is empty and Amend is off, and reads "Committing…",
disabled, while `vcs.commit` waits on the backend, whichever way it was run.

A backend serves three methods: `commitOptions(repository)` (the toggles, all off
at first), `commitMessage({ repository, options })` (the message the options
suggest, or null), and `commit({ repository, message, options })`, which commits,
asks the user for what it needs itself, and answers `{ summary }`, or null when
the user cancelled. A failure rejects. When an option toggles and the suggestion
changes, the panel replaces the draft with it and puts the user's draft back when
the suggestion goes away. `vcs.commit` refuses an empty message, except while
`amend` is on, before calling the backend. Afterwards it raises a "Committed
<summary>" notice, or the failure as an error notice, each with a Show Output
action, and asks for the repository's status again.

`vcs.focusCommitMessage` (Cmd+Alt+C) shows the tool window and focuses the message editor, and Cmd+Enter in an
editor runs `vcs.commit.fromMessage`, which commits only when the editor is in
the Changes tool window.

A successful commit records its message in the repository's `history` list (the
host keeps the newest 50). `vcs.commitMessageHistory` (Ctrl+M in the panel's
message editor, through `vcs.commitMessageHistory.fromMessage`) opens a picker
over it, the subject as the label, and replaces the draft with the chosen message
as one undoable edit; with no history it raises a notice.

## Current ref

The `vcs.ref` status item, at the right end of the bar, shows a branch icon, the
label of the `ref` the backend's last status reported, and its tooltip. The ref may carry a `command`, which a click runs; Git's
opens its repository's menu, which in a window with several repositories sits one level below the repository list. The menu has Actions (Pull, Push, Fetch, New Branch…, and Stash…, which opens Stash, Stash Including Untracked, and Apply, Pop, and Drop Stash as a nested level that picks from `git stash list`, Drop confirming), Local Branches (the current one first), and Remote Branches. Enter on a branch checks it out, and Cmd+K lists Checkout, Rename…, Delete, and Merge into Current for the branch. A conflicting pop or merge raises an error notice and keeps the work. A push first writes the outgoing commits and their stat to the Version Control output and names their count in its notice (with nothing outgoing it only says so); with no upstream it sets one, asking which remote when there are several. In a multi-repo window `Git: Menu` opens the repository list (`name  branch ↑↓`, the focused file's repository first), and every other Git palette command asks which repository with that list unless it was given a `repository` argument. Git's label appends `↑ahead ↓behind` counts against the
upstream when either is non-zero. While a backend reports an operation
through `vcs.busy`, the item shows a busy icon and that label as its tooltip. Each window shows the ref of the repository
of its focused editor's file, falling back to that of its first root; a window
with neither, or a backend with no ref, shows nothing. It is recomputed when the
focused editor, a window's roots, the windows, or a repository's status
change.

### Hunk toolbar in a diff

A file's diff tab (the [Changes view](#changes-view)'s) shows the same toolbar
for the hunk at the caret of its modified editor, which is a view of the
working document the gutter already follows. `@knot/vcs` records the tab each
of its diffs opens in, and keeps a zone `vcs.hunk` open in that editor with
only the toolbar: the badge, Previous and Next Hunk (the diff's own commands, so they
[step](#stepping-across-files) too), the backend's buttons, and
Discard Hunk, without Compare (it is a diff already) and Copy (the original
lines are on screen). The zone moves as the caret moves between hunks, closes
on a line outside any hunk, and follows staging and edits. Inline, it sits
above the hunk's original lines. A diff never opens the popup: Show Hunk (the
gutter mark) only moves the caret to the hunk, and Next and Previous Hunk leave
the popup of a plain editor alone.

## Navigation

`vcs.nextHunk` and `vcs.previousHunk` (F7 and Shift+F7 in editors in the Knot preset,
`]c` and `[c` in Vim mode) diff the focused editor against its cached baseline
and move the caret to the first line of the nearest hunk, wrapping at the ends.
A removal's line is the one that followed the removed lines. While the
[hunk popup](#hunk-popup) is open on the focused editor, it moves to the new
hunk. A document without a baseline or changes leaves the caret where it is.

Staging has keys in editors: `vcs.stageFile` and `vcs.unstageFile` (Mod+Alt+A
and Mod+Alt+Shift+A, also on the rows selected in the Changes tree, where the
backend's action marked with the `stage` or `unstage` role runs on those whose
group has it),
`vcs.discardHunk` (Mod+Alt+Z), and `vcs.stageHunk` and `vcs.unstageHunk`
(Cmd+Y and Cmd+Shift+Y on macOS, Ctrl+Alt+Y and Ctrl+Alt+Shift+Y elsewhere).
The hunk commands run the backend's hunk action for the hunk at the caret, then
move the caret to the next hunk. Stage and Unstage File leave the comparison
with the index to the backend, which answers whether it wrote: the staged text
`@knot/vcs` caches lags a write until its baseline fetch lands.

## Showing changes

`vcs.showChanges`, titled Show Diff and bound to Cmd+D
(Ctrl+D elsewhere) in editors, opens the focused file's diff through the `diff` contract of
[`@knot/diff`](#the-diff-package), which `@knot/vcs` requires: the baseline as
a snapshot labeled with the backend's ref (or "Baseline" without one), against
the document, which stays editable. It starts the caret at the hunk popup's line, or the
caret's line from the palette. A file without a baseline leaves
the command unavailable, and a file equal to its baseline raises a "No changes"
notice instead of a tab. The diff opens as the pane's preview tab. Each document keeps at most one such diff: a second
request closes the open one and opens a new tab. The open diff's original side
is replaced when the baseline is fetched again, and the tab closes when the file
has no baseline any more or the document closes. The diff also gets the baseline's `staged` text, which
the diff package uses to draw staged hunks dimmer; a refetch replaces it too, with the
baseline when nothing is staged.

### Diff base

A file's diff compares the working copy with the baseline (`head`) or with the
staged text (`index`). The `vcs.diff.base` setting picks the base a new tab opens
with, and `vcs.showChanges` and `vcs.showFileChanges` take an optional `base`
argument that overrides it. A request with a base other than the open tab's
switches that tab in place; one without a base shows the tab as it is. The
toolbar's Compare with Staged button, pressed while the base is `index`, switches
the open tab through `vcs.toggleDiffBase` and never writes the setting. Against
`index` the original side is labeled "Staged" and nothing is dimmed. The diff's
hunk toolbar then follows the staged text's hunks against the buffer: it has no
Staged or Unstaged badge and no Unstage Hunk, Stage Hunk acts as before, and
Discard Hunk restores the staged text's lines. A refresh keeps each tab's base.

## The diff package

`@knot/diff` opens comparisons as composite tabs and serves the `diff` contract
(`open`, `setText`, `keep`, `activate`, `close`) to packages that show one; `open` takes `preview` for the pane's preview tab. A tab is a row of two
editors, `original` and `modified`, with a connector strip between them. A side
is an open document, which the tab edits, or a read-only snapshot held in an
extension buffer; `setText` on a snapshot shows a new buffer, as a read-only
buffer takes no edits. After each edit of either buffer, debounced by 150 ms,
the package compares them natively and, from the hunks and the revisions they
describe, paints line bands and gutter wedges on each editor as view
decorations, sends the strip's links, and links the editors' scrolling. It
asks `diff()` for `inline` ranges and paints the words a replacement hunk
changed as `diff.removed.inline` on the original and `diff.added.inline` on the
modified editor, over the line band. A
comparison that an edit raced is dropped, and the edit's own notification
compares again.

`open` takes an optional `staged` text, and `setText` replaces it with the side
`"staged"`. A hunk is staged when the modified side matches that text where it
changed, by the [gutter's rule](#gutter); the bands, wedges, strip links, and
inline blocks of a staged hunk use the dimmer `diff.added.staged`,
`diff.modified.staged`, `diff.removed.staged`, the `.background.staged` forms
of the three band colors, and the `.inline.staged` forms of the two word
colors, all defined by the package.

The `diff.ignoreWhitespace` setting picks whether a tab opens ignoring
whitespace-only differences, and `diff.toggleIgnoreWhitespace` (a toolbar
button, pressed while on) switches an open one; every comparison of the tab
passes it to `diff()`.

The `diff.layout` setting picks how a tab opens, and `diff.toggleLayout` (a
toolbar button) switches an open one. Inline keeps only the `modified`
editor and drops the strip and the scroll link; the package shows each hunk's
original lines above the modified lines they precede as block rows sourced from
the original's buffer, banded `diff.removed.background`, with the original's
changed words as `diff.removed.inline` block `highlights`. Switching keeps the
modified editor, its caret, and its focus, and fails with `DocumentUnsaved`
when the original is a document with unsaved changes.

`diff.nextHunk` and `diff.previousHunk` (F7 and Shift+F7 in the Knot preset in a diff's
editors, `]c` and `[c` in Vim mode, and the tab's toolbar) move the caret of the
focused side (the modified one inline) to the first line of the nearest hunk, wrapping at the ends. In a
diff given `steps`, the first press past the last or first hunk leaves the caret
and names the file that follows, and a second in the same direction runs its
step; moving the caret, an edit, or the other direction forgets the first press.
A diff without hunks does the same, and where no file follows a message says so.
`setSteps` replaces or removes the steps, and `start` on `open` and `activate`
places the caret at the first or last hunk. The package knows only a step's
label and command, not the list of files. Both
editors hold the `diff` key context while the tab is open, and the package
releases its snapshots when the tab closes.

`diff.applyToRight` and `diff.applyToLeft` (Ctrl+Alt+Shift+Right and Left, the
toolbar's Apply buttons, and the strip's arrows) replace the target side's
lines of one hunk with the source side's: the hunk at the focused editor's
caret, or the one a `{ side, line }` argument names. They are unavailable when
the target is a snapshot or the caret is on no hunk. The edit is one
`applyEdits` at the diffed revision, computed by a pure function in
`hunks.ts`, so it is one undo step and the edit's own notification rediffs. In
Vim mode in a diff, `dp` puts the hunk from the focused side into the other and
`do` obtains it from the other, through a `toward` argument of the apply
commands.

A diff opens with its unchanged runs hidden when `diff.collapseUnchanged` is on:
a run longer than `2 × diff.contextLines + 3` lines hides all but the context
lines beside a hunk (the first and last runs keep none at the text's ends), as
[hidden folds](editor-and-languages.md) on each editor. Both sides hide the
same lines of a run, so rows stay aligned, and the package mirrors each side's
fold changes onto the other with `onDidChangeFolds`, mapping lines through the
hunks; a change that arrives while the sides are being compared again is
mirrored after it. A comparison never refolds: folds follow edits, and the
package only expands a fold a changed hunk has come to touch. The one
exception is `setText` with `refold`, which `@knot/vcs` passes when a file diff
switches its base: if the tab hides any run, the next comparison collapses
afresh. Inline shows
only the modified editor's folds, and the original's return with the side by
side layout. `diff.toggleCollapseUnchanged` (a toolbar button) expands every
hidden run, or collapses afresh when none is hidden.

The tab's toolbar shows the position of the caret's hunk (`2 / 5`), Previous and
Next Difference, Collapse or Expand Unchanged, the `actions` the opener passes to `open` or replaces with
`setActions` (those with `placement: "end"` go after the spacer, and `toggled` draws a button pressed), and, after a spacer at the right, the opener's end actions, Ignore Whitespace, and the layout switch. For a file's diff `@knot/vcs` supplies the backend's hover actions on files for the
groups listing the file (Stage or Unstage, Discard All Changes), then Open File, and
Compare with Staged at the right, and refreshes them with each snapshot.

A diff tab is titled `Diff: <file name>`; its tooltip lists the file's path and
both side labels, and a header above each editor (one above the inline editor,
`original ↔ modified`) shows the labels.

`diff.compareWithSaved` (Compare with Saved) opens a diff of the focused
document's file on disk against the document, which stays editable; it is
unavailable for a document without a file. The original side is a read-only
snapshot labeled "On Disk", read once with `files.readText` in the document's
language, and it does not follow later disk changes. The caret starts at the
editor's caret line, the diff opens as the pane's preview tab, and equal texts
raise a "No differences from the file on disk." notice instead of a tab. Each
document keeps at most one such diff: a second request closes the open one and
opens a new tab.

## Git

`@knot/git` declares the `process` entitlement, implicitly granted to a bundled
package, and runs `git`; without it on the `PATH` it raises one notice and does
not register.

- **Repositories** come from `git rev-parse`. A root URI is derived from
  `--show-prefix` and the directory's own URI, never from Git's absolute path,
  so a symlinked directory still matches document and window URIs.
- **Baseline** is HEAD, read with `git cat-file --filters` so it is the
  checked-out text. A staged rename reads the old path's text, found as the
  origin in the status entry. Any other file in the index but not in HEAD has an
  empty baseline and shows as added. The text at a commit is read the same way.
  The status that finds renames is read only
  for files the index holds and HEAD lacks, and shared by those asked for at
  once. Reads set `GIT_OPTIONAL_LOCKS=0`.
- **Freshness** comes from `files.watch` with `includeHidden`, since `.git` is
  hidden. For each repository it has served, `@knot/git` watches the git
  directory (HEAD, the index, `packed-refs`) non-recursively, the common
  directory non-recursively when it differs, and the common directory's `refs`
  recursively, and reports `changed` to `vcs`. The object store is not watched.
  A watch ends when the git directory is gone, and the next lookup of a file in
  that repository watches again. `repositoriesChanged` is reported then, when
  `.gitmodules` or a submodule's checkout changes, when `git status` lists a
  nested repository it did not before or no longer does, and when a repository
  appears below a root that is in none, which is watched for that. The repository's working tree is watched
  recursively too, and a batch with any file the ignore policy keeps reports
  `statusChanged`; a batch of only ignored files, such as a build's output, is
  skipped. The actions that change a repository (stage, unstage, discard,
  the hunk actions, commit, branch operations, stash, fetch, pull, push) do
  not wait for the watches: after `git` exits they call `changed` and await it,
  so a control's [running state](semantic-ui.md#running-controls) lasts until
  the change shows. The watch then reports the same index write, so `changed`
  first notes the index's `files.stat` version, and a batch whose only relevant
  entry is the repository's own index, still at that version, is skipped. The
  watcher can report the write before `git` exits, so such a batch waits while
  an operation that writes only the index (stage, unstage, discard, the hunk
  actions, applying a stash) runs and notes the version. The
  version is read before the refresh, so an outside write that lands earlier is
  covered by it, and a later one has another version.
- **Blame** is `git blame --porcelain HEAD -- <file>`, with the messages read
  from one `git log`; a staged rename is blamed under its old path.
- **Log** is `git log` in its default order, which walks only the commits it
  lists, where a topological order would walk the whole history. The cursor
  holds the commits left to walk from, so a deep page costs as much as the
  first and later commits never shift it. A filtered log hides the commits in
  between, so its cursor is the starting commits and a count to skip. A file's
  log is read from its start for each page, since `--skip` misses the renames
  that `--follow` needs. A commit's details are one `git log -1` that compares
  with the first parent, or with nothing for a root commit, whatever the
  repository's settings for merges and roots.
- **Status** is `git status --porcelain=v2` against HEAD: a staged file edited
  again is `modified`, and a staged rename is `renamed` at the new path. Git's
  two columns collapse into one HEAD-relative status, so a file added to the
  index and then removed from disk is not listed. Untracked files are listed one
  by one until 2,000 are seen; past that the listing is cut short and each
  untracked folder is one entry. The same call's `--branch` headers give the
  ref, so showing it costs no `git` call of its own.
- **Groups** come from the same `porcelain=v2` output, one `git` call per
  refresh: Staged (index column set), Unstaged (worktree column set), Conflicts
  (`u` entries, listed only when there are any), and Untracked (`?` entries). A
  staged file edited again is in Staged and in Unstaged.
- **Actions** are commands `@knot/git` registers outside the palette, each one
  `git` call per repository over literal pathspecs: Stage (`git add`) on
  Unstaged, Conflicts, and Untracked; Unstage (`git restore --staged`) on
  Staged; Discard (`git restore`, or deleting untracked files) on Unstaged and
  Untracked, after a confirmation; and Discard Including Staged (`git restore
  --source=HEAD --staged --worktree`) on Staged and Unstaged, menu only and
  after a confirmation. Each takes several rows, of any group and repository,
  under one confirmation, and acts only on the files a row's group lists at or
  below its path, so a folder or header never touches another group's files.
  Discarding changed and untracked files together takes one call for each kind.
  A repository that fails does not stop the others. A file that is added but not
  in HEAD is unstaged and left on disk as untracked.
- **Busy** blocks overlap. Every operation that changes a repository (the
  actions above, the hunk actions, commit, branches, stash, fetch, pull, push)
  runs under one lock in `@knot/git`, and while it is held `git.busy` is set as
  an application key context and the operation's label ("Staging…",
  "Checking out…", "Pushing…") is reported through `vcs.busy` for its
  repositories. Those commands, and `@knot/vcs`'s stage, unstage,
  discard-file, and commit commands, require `!git.busy`, so the palette and
  keys skip them and the Changes tree, toolbars, hunk popup, and Commit render
  disabled. The key does not name a repository, so an operation blocks Git in
  every repository of the window. A command already dispatched when the lock is
  taken is refused with a "Git is busy" notice.
- **Stage and Unstage Hunk** (`git.stageHunk`, `git.unstageHunk`) are the
  backend's `hunkActions`, also on the palette for the hunk at the caret. They
  read HEAD, the index entry, and the buffer's text, find the hunk of HEAD
  against the buffer at the line, and edit the index entry: staging replaces the
  index's lines that differ from the buffer there with the buffer's, unstaging
  replaces the index's lines that differ from HEAD there with HEAD's. The text
  is written with `git hash-object -w --stdin --path` (clean filters apply) and
  `git update-index --cacheinfo`, keeping the entry's mode, so unsaved edits stage as
  they show and the working file is untouched.
- **Commit** runs `git commit -F -` with the message on stdin, adding `--amend`
  and `--signoff` for the options of the same name; Amend suggests HEAD's
  message. With nothing staged and tracked files changed, it confirms "Stage all
  changes and commit?" in the caller's window and adds `-a`; untracked files are
  never included. It is logged through `gitLogged`, so a failing hook shows in the
  output.
- **Output** is the Version Control tool window (`vcs.output`, bottom right, text
  frame that follows its end), which `@knot/vcs` owns. A backend reports each
  command the user started through `vcs.log` (command line, stdout and stderr,
  failure), never its background reads, and the log keeps the last 256 KiB. It
  shows no whitespace marks, and opens from its stripe button, the Changes
  toolbar (`vcs.toggleOutput`, which also hides it; its button draws pressed while the output is shown), or `vcs.showOutput`. Git logs
  its actions through `gitLogged`. With the `vcs.debug` setting on, `vcs.trace`
  lines (timestamped watch batches, `changed` calls, status and ref
  landings, each `git` fork with its arguments and duration, and a tally of the
  forks of each burst) join the log.
- **Ref** is the branch name, or the short commit ID when HEAD is detached; an
  unborn branch keeps its name.

## Tests

`extensions/@knot/vcs/test` tests the pure modules of `@knot/vcs`, and its
registry and state over an in-memory host. `crates/knot-ext-vcs/tests`
runs the packages in the launched product in three tiers. `@knot/vcs` behavior
(gutter, popup, diff toolbar, Changes view, decorations, commit panel, output) runs
over `fake.js`, an in-memory backend that hidden `test.vcs.*` commands script
and that records what it is asked to change. `@knot/git` correctness
(baselines, staging, commits, status, ref, branches, stash, remotes) runs over
temporary repositories without the file watcher, since Git reports its own
writes. `watch.rs` keeps the few tests of changes made outside Knot, which
need the watcher. `knot::test_support::git` runs git isolated from the
machine's config, with `GIT_OPTIONAL_LOCKS=0`, so its reads never take the index lock
the extension's writes need. A missing `git` is untested.
