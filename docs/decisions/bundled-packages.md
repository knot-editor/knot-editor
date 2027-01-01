# Bundled packages decisions

Product workflows built as bundled JavaScript packages on the public API. The
[decisions index](../decisions.md) lists every topic, and the
[documentation guide](../README.md#decisions) sets the entry rules.

## Go to Line and the editor handle

Go to Line is a mode of the bundled `@knot/search-everywhere` package rather
than native code, because a workflow that only reads lines and moves the caret
should prove the public API: it forced the editor handle, line lookups from the
line index, and live input, which a Vim mode, occurrence highlighting, and
language tooling need as well. Its handle lives within the command's invocation
and resolves the captured presentation on every call, so it cannot outlive its
tab or act on a view nobody invoked it in; modes use the long-lived
[editor handle](extension-host.md#editor-handles) instead. Columns are computed
in JavaScript from one line's snapshot, so a large file never crosses the
boundary whole.

It is a picker mode, not its own package, because line navigation is the same
"go to" gesture as files and buffers: one live preview serves the Line tab and
a bare `:N` in any tab, and `editor.go-to-line` stays as the command and
binding that start the picker on the Line tab. The picker's one line row
carries the message, so the picker needed no message line. Previews run one at
a time and the picker restores the original view on dismissal, because queries
overlap.

The reveal recenters only when the target was off screen, as VS Code's Go to
Line does, so short hops never jolt the view. The message line copies Zed's
wording, which changes less as one types than VS Code's prompts. The current
position is shown as placeholder text, as in Zed.
`commands.unavailable()` exists so a handler can report that it does not apply,
the counterpart of `invalidArguments`.

References: [editor views](../architecture/editor-and-languages.md#editor-views),
[commands](../architecture/commands.md#extension-execution), and
[extension guide](../extension-api/commands-and-keys.md#register-a-command).

## Search Everywhere

Go to File, buffer switching, and the command palette are one tabbed picker
(All, Buffers, Files, Actions, and Line when the window has an editor) in
`@knot/search-everywhere`, differing only in the tab they start on, so each
query is matched, ranked, and highlighted by one implementation. Scope is chosen
only by tab: IntelliJ-style prefixes (`>`, `@`) were rejected as a second syntax
to learn beside tabs, and `:N` stays because it parameterizes a row rather than
selecting a scope: it previews a line without leaving the tab. Commands chosen from
Actions rank first through the `history` primitive, so the palette needs no
native command history or stored record. Recent files are not a separate tab: Buffers orders open documents by recent activity, and Open
Recent stays its own command because it lists files outside the window's roots.
Buffers has its own binding because a preset keymap cannot bind arguments, which
is why Go to Buffer is its own command.

`workbench.show-command-palette` stays native so a failed or disabled package
cannot leave the editor without a way to reach the extension report or Close.
A minimal native palette (titles only, no bindings, descriptions, or recents)
is the fallback; keeping the full native palette beside the package was
rejected as two implementations of one list. Search Everywhere is cmd-t on
macOS, the key VS Code and Zed give workspace symbols; Windows and Linux leave
ctrl-t to the shell, so it has no key there.

References: [semantic UI](../architecture/semantic-ui.md#extension-transient-interactions),
[commands](../architecture/commands.md).

## Bundled Vim mode

`@knot/vim` is a bundled JavaScript package on public APIs only, because it is
the acceptance test for the editor API; native modal editing and a Helix-style
model were rejected. A JavaScript state machine parses typed text, since native
key sequences cannot enumerate counts. Visual mode keeps its own anchor, and
ordinary text math, over line snapshots, stays pure. Indentation, joining, `%`,
and visual rows invoke native commands so they follow the language. The unnamed
register is the system clipboard, as `clipboard=unnamedplus` makes it, with a
remembered linewise flag. `ctrl-w` treats a window as a tab, as other editors'
Vim modes do, so `c` and `q` close the tab and cycling skips docks. `.`,
counted inserts, and macros replay input from an
[editor recording](../architecture/commands.md#recording) through the package's
own parser and ordinary command dispatch, so a replay targets the editor that
started it and a macro stops when focus leaves that editor, since following
focus waits for [D223](../roadmap.md); visual-block waits for multiple
selections.

Search and substitution run on the buffer's native regex `find` and `replace`
rather than a second matching engine in JavaScript, so no text crosses the
host boundary and `:s` is one revision-checked edit and one undo step. Patterns
are written in Vim's syntax and translated to the engine's by a pure function,
because Vim users type Vim patterns; a setting selects the engine's own syntax,
as Find's regex mode reads it. Atoms the engine cannot express (`\zs`, `\ze`,
lookaround) fail with an error instead of matching differently, and a custom
engine to cover them was rejected as too costly for their daily use. The
last pattern and direction are Vim's own, apart from Find's query. Earlier
entries of the `/`, `?` and `:` prompts and of Find's fields are a generic
input `history` option, with a separate list per package, since a Vim pattern
recalled into Find's literal search would be noise.

The Ex commands that need Knot's help (`:e!`, `:w <file>`, `:sav`, `:wa`) rest
on generic primitives any extension can use, `documents.reload`,
`documents.save`, `files.writeText`, and a native Save All, rather than
Vim-only native code. `:e!` reuses the undoable external-change reload, so Undo
takes a revert back, which Vim cannot do. `:qa!` quits as `:qa` does, since
quitting keeps unsaved text. Buffers are tabs, as windows are, so Vim buffer
numbers are not supported. Range commands compute their text over line
snapshots and apply it as one edit, so each is one undo step.

References: [extension guide](../extension-api/commands-and-keys.md#bind-keys-and-modal-contexts),
[text search](../architecture/core-and-buffers.md#text-search),
[settings](../settings.md#bundled-packages) and
[roadmap](../roadmap.md) (D142, D201, D206, D208, D223).

Letter marks of files are named bookmarks of `@knot/bookmarks`, reached
through its contract, so a mark persists across restarts, shows in the gutter,
the Bookmarks tool window and the picker, and `:delmarks` deletes the bookmark.
Marks in buffers without a file stay in Vim's per-buffer map, since a bookmark
needs a URI, and special marks stay inside Vim. `:marks` renders a read-only
tab like the search results, and Enter on a row jumps to the mark.

`ctrl-o` and `ctrl-i` run the native Back and Forward rather than a jump list
of Vim's own, so they cross files and share entries with links, search
results, and other packages' jumps; a list per editor could not. Jump motions
mark their jump through the API. `''` stays inside Vim, since it returns within
the editor to the position before the latest jump and needs no history.

## Bookmarks

Bookmarks are a bundled package on public APIs, with no native primitive: each
bookmark is a native document mark kept in step with a gutter dot contribution
while its file is open, and a storage record otherwise, so a bookmark follows
edits and returns when its file opens again. A tool window beside the picker
serves browsing a list that stays visible, and the picker serves quick jumps
with a preview. Both group bookmarks by the window's current file, files under
its roots, and the rest, not per project: the rest show the badge of the
project owning their file, from `@knot/projects` when installed. Vim's letter
marks are stored as named bookmarks, lowercase unique per file and uppercase
global as in Vim, so one list holds every kind.

References: [semantic UI](../architecture/semantic-ui.md) and
[packages](../extension-api/packages.md).

## Bundled explorer

The explorer is `@knot/explorer`, built only on public API, rather than native
code with an extension veneer: every gap it exposed (icon references, gestures,
reveal, speed search, inline editing, `files.copy`, `files.reveal`) was closed in
the API for all extensions, so the package proves the surface and the native
workspace tree and its private path are gone. Cut and Copy keep the taken item in
the extension rather than the system clipboard, so pasting text elsewhere never
meets a file and the clipboard holds only text. Multi-select
is roadmap item D177.

Compact folders follow IntelliJ
([behavior](../architecture/workbench-and-lifecycle.md#workspace-roots)). The
split lasts only for the window's session, because remembering it needs storage
per project. The package follows each chain from its listings when the parent
loads, so the tree API stayed unchanged, at the cost of listing every visible
subfolder.

The explorer refreshes from the file index's applied batches
(`files.onIndexChanged`) rather than a watch of its own: with its own watch, a
batch could arrive before the index applied the same change, and the reload
listed the old tree. Batches pass on unchanged rather than diffed into
per-change events, because a listener only needs to know what to re-read.
Rows, chains, and sorting stay in the package; a native file tree was
rejected to keep the explorer on public API.

References: [extension guide](../extension-api/ui.md#activation-selection-and-editing-in-trees)
and [semantic UI](../architecture/semantic-ui.md#extension-trees).

## Bundled project registry

`@knot/projects` owns project records while native code owns workspaces and
roots, so project identity and policy stay in JavaScript while the application
keeps every private bypass closed. A window belongs to a project by its root set
rather than a stored binding, which is rederived at activation, so a restart can
never resurrect a stale association. No two projects share a root set, so the
match is unambiguous, while one folder may belong to several projects.

Every folder set a window shows is remembered automatically as an unnamed
project, as in VS Code and Zed, because asking for a name made remembering opt-in
and most folders were never remembered. Names are therefore optional labels that
are not unique; the root set is the identity users can tell apart, so pickers
show roots beside the name. Unnamed projects are bounded by count, oldest first,
sparing named and active ones and ones holding retained text; an age limit was
deferred until daily use asks for it.

Projects follow root edits, so a project stays one root set across its windows
without a separate Add Folder to Project command. Clearing the roots, or choosing
another project's set, unbinds the window rather than merging projects.

Which project owns a file is a `projects` contract served by `@knot/projects`,
because only the registry knows projects without a window, and an alternative
project manager replaces it by serving the same contract. The owner is the
deepest containing root, the most recently opened among equals, and a missing
project still owns its files. Storing names and colors in native workspaces was
rejected, since they exist only while a window shows them.

References: [projects](../architecture/workbench-and-lifecycle.md#projects) and
[automatic tool-layout memory](../architecture/workbench-and-lifecycle.md#automatic-tool-layout-memory).

## Project picker

Projects are reached through one picker, opened from the toolbar widget or a
key, rather than a sidebar tool, as IntelliJ, Zed, and VS Code do: a project
is something you switch between, not a tree you browse, and a tool window had
to be shown, hidden, and kept out of the native explorer's way. The picker is
the generic extension picker with sections, badges, row actions, and an
alternate accept, so Search Everywhere can adopt them. A project's row
actions (rename, color, forget) close the picker and the package reopens it
with the earlier query, because a window holds one transient at a time.

Colors are ten theme keys, not stored hues: a theme chooses any ten, and a
project with no color gets one from a stable hash of its ID, so two windows of
different projects tell apart without a choice. The badge alone was too small
to tell windows apart, so a window also tints its toolbar with the color. The
window title is composed natively from an extension's prefix and the active
tab, so the host knows nothing about projects and the title follows tab
changes without a round trip.

References: [projects](../architecture/workbench-and-lifecycle.md#projects) and
[extension pickers](../architecture/semantic-ui.md#extension-transient-interactions).

## Project sessions

Each project's session is its own record, separate from the registry, so live
tracking writes stay small. Requiring an active session for membership protects
suspended text: tracking never binds a window to a suspended project, so it can
never overwrite the record holding its captures. Opening a suspended project's
folder by hand instead restores the project through the switch, which already
owns captures, rather than through a second restore path. Losing
the last window by closure suspends without captures because closure already
decided about dirty documents. A record with an unknown schema is preserved and
blocks orphan reconciliation, because a newer version's record may reference any
capture.

Switching closes every source window and creates every destination window, so
each window's record is self-contained and no leftover presentation leaks into
another project. Active records describe membership only, because automatic
recovery and hot exit already protect live dirty text. Captures are released
only after the record dropping them is durable, and orphans are reconciled at
activation rather than released implicitly.

Switching retains text and durably suspends the source before the native commit,
so a failed, cancelled, or interrupted switch never loses text: the suspended
record is a valid suspension of a still-active project that the next tracking
write reactivates. A racing edit retries with fresh captures, up to three times.
A partial restore commits and reports the skipped entries rather than rolling
back, because the source is already durably suspended.

References: [projects](../architecture/workbench-and-lifecycle.md#projects) and
[session replacement](../architecture/workbench-and-lifecycle.md#session-replacement).

## Project inference

`@knot/projects` infers a project from the nearest `.git` ancestor of an opened
file, inside the registry package rather than a separate one, because adopting a
project needs its switch path and a second package's root changes would race
its tracking. Only `.git` counts, file or directory; other version-control and
language markers wait for a real need. The filesystem root and the home
directory never count, through an exact `homeUri` host fact rather than a path
depth heuristic, so a dotfiles repository at the home directory cannot claim
every loose file under it.

Inference never asks. A window without roots that holds only the opened file
adopts the checkout automatically, because launch placement created that window
for the file and rooting it cannot surprise; everything else is a command. A
confirmation after opening was rejected: it appeared over a file already shown,
Cancel undid nothing, accepting moved the file, and it needed dismissal memory.
Asking before opening would put an extension callback on every open and launch
path, and a status-bar offer cannot be per window.

A checkout the registry already knows, the common case because every root set
is remembered, opens through the switch, which carries a rootless window's tabs
into the restored project or keeps a rooted window and its project untouched.
Setting the roots and letting tracking restore the project was rejected: the
window holding the file is not reusable, so the session opened in yet another
window. Adding the checkout as a root of a rooted window would silently change
that project's identity, and a plain switch from it would close its project's
windows.

References: [projects](../architecture/workbench-and-lifecycle.md#projects).

## Version control backends

`@knot/vcs` owns what every backend shares, and a backend such as Git only
answers questions about repositories. Each passes its functions to `vcs`, the
one contract, so several can be active at once and a backend is withdrawn as
soon as its package stops, since the host disposes what the package held.

A contract served by the backends was rejected: `client()` binds only the
newest registration, so each backend would need a contract of its own, built
by a factory, and `@knot/vcs` would notice that one stopped only when a call to
it failed.

References: [version control](../architecture/version-control.md) and
[sharing between packages](../extension-api/packages.md#share-a-feature-with-other-packages).

## Version control status

File status is measured against the baseline, HEAD for Git, rather than the
index, so it agrees with the gutter; the index and worktree split lives in the
[changes view](#version-control-changes-view) groups. It reflects files on
disk only, as in VS Code, since unsaved edits already show in the gutter.

A backend serves `status` as a snapshot of the changed files and `@knot/vcs`
paints it, rather than each backend decorating resources itself, so one
vocabulary of statuses, colors, and badges serves every backend and nesting is
resolved in one place. `@knot/vcs` sets folder colors itself instead of using
`propagate`: colors that propagate from one source onto a folder are picked in
hash order, so a folder with a modified file and an untracked one would take an
arbitrary color.

Git lists untracked files one by one so each gets its badge, but only up to
2,000: unbounded listing overran the then 32 MiB extension heap at roughly
25,000 files, so past the limit the call is killed and untracked folders are
listed collapsed. With the limit, a refresh after an on-disk change took about 0.2 s
on clones of two repositories of about 15,000 files, and about 0.4 s with
60,000 unignored untracked files.

References: [version control](../architecture/version-control.md#file-status).

## Version control changes view

Groups travel in the `status` answer beside the HEAD-relative `files`, rather
than through a second method: one `git` call per refresh and one coalesced pull
keep the groups and the decorations from disagreeing, and the existing `changed`
and `statusChanged` triggers apply unchanged.

A backend declares its actions as references to its own commands, run with
`{ repository, group, path }`, rather than as callbacks or a fixed set of Stage
and Unstage verbs: no callbacks cross a contract, and the backend decides what an
action means and asks for its own confirmation. Actions take a file, folder, or
group pathspec, not a selection of several rows, since multi-select is a
roadmap item. Git's actions act on the files the group lists below the path, so
a folder in Unstaged never stages or discards files of another group.

Copy Path, Copy Relative Path, Copy File Name, and Reveal are native commands
that act on `{ uri }` or the command's resource, listed once in the `resource`
menu, rather than commands the explorer exports: the changes view and
tabs would otherwise depend on the explorer package, or each repeat the four
commands.

Stage and Unstage are hover buttons, as in VS Code; Zed-style row checkboxes
would need a tree row checkbox and may replace them after use.

Next and Previous Difference go on into the next file, as in IntelliJ, so a set
of changes is reviewed with one key. It takes two presses, the first naming the
file: a jump on the first would leave the file unnoticed. How the diff was
opened decides, since only a row of a list of files says which one follows; Show
Diff and a file's history are about one file. Steps stay in one group, because a
file with staged and unstaged changes is in two and has one diff, so going on
into the next group would visit it twice.

References: [version control](../architecture/version-control.md#changes-view),
[stepping](../architecture/version-control.md#stepping-across-files),
and [file commands](../architecture/commands.md#file-commands).

## Version control commit

A backend commits through one `commit` method that asks its own questions, such
as Git's stage-all confirmation, rather than a protocol of follow-up requests:
no callbacks cross a contract, and the backend knows what it needs. A served
method shows the prompt in the window of the call it receives. Options are data
the backend lists (`commitOptions`), and the message they suggest is a second
method (`commitMessage`), so Amend's HEAD message needs no knowledge of Git in
`@knot/vcs`; the package only knows the option ID `amend`, to allow an empty
message while amending.

The panel's repository is the one of the file last chosen in the tree, not the
selected row: a tree's selection is readable only by a command running in the
tree, so the panel could not follow it, and a click on a file already runs a
command. The panel has no header naming the repository; its editor placeholder
does. Cmd+Enter is bound in every editor, because a binding cannot be scoped to
an editor of one tool window, so its command declines outside the Changes tool
window.

References: [version control](../architecture/version-control.md#commit-panel).

## Version control log

A file's history is a tab beside the log with the same contents, so paging,
details, and diffs work the same in both. As a filter of the one log it replaced
the commits the user was reading, and only one could be open. The tabs are those
of [layouts](../architecture/workbench-and-lifecycle.md#layout-tool-windows), which a package
closes and selects, rather than of a container tool window, which holds only
terminals: letting one hold any view adds splitting and dragging, which the log
does not need. A filtered list and a history have no graph:
the matching commits leave gaps, and Git gives no usable parents for a followed
file. A branch does keep the graph, since every commit it reaches is listed.

A history lists one branch, the current one at first, while the log lists all:
`git log --follow` tracks one name at a time, so walking several branches ends
a history at a rename once a branch that still has the old name has a newer
commit, and misses changes under the old name.

Backends answer commits with their parents and `@knot/vcs` lays out the lanes,
so no backend draws. Git lists in its default order rather than `--topo-order`,
which walks the whole history when the repository has no commit-graph file: the
first page of 200 commits of Go's 62,000 took about 20 ms and 28 MB against
482 ms and 132 MB. The price is that wrong commit dates can list a parent before
its child, which the lanes tolerate. The cursor holds the commits left to walk
from rather than a count to skip, which took 159 ms instead of 20 ms for page
100 and shifts when commits are made while paging.

Diffs compare with the first parent, merges included, so a merge shows what it
brought into its branch.

References: [version control](../architecture/version-control.md#log-and-refs).

## Hunk popup

The popup shows only the baseline's lines, banded as removed, with the current
lines left in the editor beside it, rather than a baseline-against-current
diff: the editor already shows the current side, and `diff` reports no
changes inside a line to highlight. A pure insertion shows only the toolbar,
as IntelliJ does, because an empty editor read as a bug; this meant letting a
popover's layout hold no view.

The popup is an [editor zone](../architecture/editor-and-languages.md#editor-zones)
between the editor's lines, as Zed shows deleted lines, rather than a floating
popover, so the deleted lines sit where they were. A removal sits above the line
that followed it. The baseline editor has no gutter and no empty last line, and
the hunk's mark color runs in the gutter beside the zone, because numbers from 1
and a zone detached from the marks read as unrelated to the document. An
insertion's zone has no strip, since its bar already marks the lines. The
package closes the zone on an edit and on a second Show Hunk on the same hunk,
since a zone does not close itself.

Names follow Git's: hunks in every command, title, icon, and the code, after
comparing editors, which split between "change" (VS Code, Zed, IntelliJ's UI)
and "hunk".

References: [version control](../architecture/version-control.md#hunk-popup).

## Git baseline

Git's baseline is HEAD, as in IntelliJ, read with `git cat-file --filters` so
the text compares cleanly with the buffer after line-ending and other smudge
filters. The index is not the baseline: it would make a staged edit disappear
from the gutter. It is the baseline's `staged` text instead, read the same way,
so the gutter dims the hunks the index already holds; the changes view's groups
show staging too. A
repository's root is derived from URIs, not Git's absolute path, because a
symlinked directory would then no longer match document URIs and window roots.

Freshness comes from watching, not polling: polling on window focus would miss a
change made in a terminal while Knot stays focused. `.git` is hidden, so the
watches opt in with `files.watch`'s `includeHidden`, a generic option that the
explorer and other watchers leave off. The object store is not watched, since it
is large and busy and no baseline depends on a change there.

Staging a hunk edits the index entry's text rather than applying a patch: the
text comes from the same three reads the gutter uses (HEAD, the index, the
buffer), so unsaved edits stage as the editor shows them, and the rule that
picks the hunks is the gutter's overlap rule, which keeps what the popup shows
and what the command does in step. A patch through `git apply --cached` would
need the saved file and Git's own hunk splitting.

A file's diff compares the working copy with either HEAD or the index, and a
toolbar button switches the open tab without writing the setting: the
choice is usually made for one file at a time, while `vcs.diff.base` stays the
default for new tabs. Against the index the hunk toolbar follows the index's
hunks, so Stage Hunk and Discard Hunk act on what the tab shows.

Every Git call passes `--literal-pathspecs`, so a file name is never read as a
pattern. `git stash -u` is the exception: with the flag it saves untracked
files but leaves them in the working tree, so stash runs with
`GIT_LITERAL_PATHSPECS=0`.

References: [version control](../architecture/version-control.md#git).

## Shared source between bundled packages

A helper any package could need, such as URI arithmetic or `isGone`, is public
API in `knot`: a third party writes the same helper, and gets the same edge
cases wrong, such as a filesystem root.

Code for one feature that several bundled packages share, such as the
compact-folder chains of the explorer and the Changes view, lives in
`extensions/lib` and is compiled into each consumer as part of its own sources.
This is what a third party gets from its own bundler, so bundled packages gain
no privileged access, and the host and its module resolution stay as they are.

The rejected alternative was runtime library packages: a library imported by
package name and evaluated in the consumer's isolate. It is the general
mechanism, but it needs host module resolution, a manifest field, load-order
rules for a package with no main, and emitted declarations, and it reopens the
[contracts](extension-host.md#extension-contracts) choice against shared
modules; it is D242. The cost of shared source is a copy of the library in
each consumer.

References: [development](../development.md) and
[roadmap](../roadmap.md) (D242).
