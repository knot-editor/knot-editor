# Documents and persistence decisions

Resource identity, workspaces, providers, and unsaved-text recovery. The
[decisions index](../decisions.md) lists every topic, and the
[documentation guide](../README.md#decisions) sets the entry rules.

## URI workspaces and filesystem providers

Normalized URIs and an async byte-oriented provider boundary keep generic
workspace and document code independent of platform paths. Documents stay
independent of workspace containment so Open and Save As can select any
resource. Local roots are trusted application boundaries, not symlink
sandboxes.

No-clobber creation, conditional replacement, and atomic installation protect
existing content, and identity changes only after successful I/O, so a failed
or racing save never leaves a document pointing at content it did not write.

Reference: [documents and persistence](../architecture/documents-and-persistence.md#uri-providers).

## Multi-root workspaces

A window's roots are one ordered list, replaced as a whole, so add, remove, and
reorder need no separate mutation API. Duplicates after normalization are
dropped rather than rejected: two spellings of one folder are the same root, so
an error would only make callers normalize first.

Nested and overlapping roots are allowed, because a monorepo and one of its
packages are both reasonable roots, and each is browsed independently. Every
root is a top-level row, even when there is only one, so root actions always
have an obvious target and there is one layout and keyboard model. Folder Open
opens a window without roots in place and any other window in a new one, as
Zed does, so root edits inside a window come only from adding and removing
folders and a window never changes which remembered folder it shows. Removing a root
never closes documents, since documents are independent of workspace
containment.

Reference: [documents and persistence](../architecture/documents-and-persistence.md#workspaces-and-resource-trees).

## Application document and root identity

Document UUIDs separate logical identity from mutable URIs, collection IDs, and
transport handles. Root identities with monotonic generations keep a clear and reinstall
from making old asynchronous directory work current again.

Reference: [documents and persistence](../architecture/documents-and-persistence.md#document-ownership).

## Semantic resource operations

Native commands and extension APIs share product operations that return
committed semantic data, because a status string or a later focus query cannot
reliably identify what was opened. Caller cancellation prevents later mutation
but does not roll back a save the shared persistence path already accepted.

References: [documents](../architecture/documents-and-persistence.md#opening-resources) and
[protected closure](../architecture/workbench-and-lifecycle.md#workbench-and-protected-closure).

## Folder selection

`workspaces.pickFolder` is a dedicated operation rather than a general resource
picker or implicit reuse of the Open dialog, because a workflow that manages
project roots needs a checked directory before deciding whether to open or
replace them; it therefore never commits roots itself. It uses the window's
transient interaction slot, so ownership, cancellation, and targeting match
other interactions, and checks the path through providers so callers need not
revalidate it.

Reference: [workspaces](../architecture/documents-and-persistence.md#workspaces-and-resource-trees).

## Extension file reads

Reads are ungated and text-only. Entitlements gate processes and the
network, the only ways file contents could leave the machine, so reading alone
exposes nothing a package cannot already leak by being installed; a read gate
would add consent prompts without a boundary behind them. Reading ignores workspace roots because the consumers look
upward from a document (EditorConfig, project settings) and outside any root.

Bytes are not exposed because no consumer needs non-UTF-8 content, and a binary
transport would be designed without one. `list` takes no sort or filter options:
the explorer wants to own its order, and a caller-supplied filter would add a
second pattern syntax beside project settings' globs.

Reference: [URI providers](../architecture/documents-and-persistence.md#uri-providers).

## Workspace trust

Trust is consent that packages honor, not a sandbox, like extension
entitlements. A decision, trusted or denied, covers its folder and everything
below it and the nearest decided ancestor wins, so a trusted `~/src` can hold a
denied vendor folder; denials are stored so Knot never asks twice. Knot asks
when a root has no decision, not when a document opens, because a folder opened
as a root is the user choosing to work in it; a document outside every root asks
only when a package needs trust. Grants live beside the entitlement grants and
only native code writes them.

Git keeps running in untrusted folders because a cloned repository cannot carry
the `.git/config` that runs commands, and terminals run the user's own shell,
so neither is gated. No Restricted Mode banner: features that need trust
degrade where they are. The Markdown preview blocks remote images in an
untrusted folder, since a repository's text could otherwise report that it was
read to any host.

Reference: [Workspace trust](../architecture/documents-and-persistence.md#workspace-trust).

## Extension file mutation

Creation and the destination of a rename never overwrite, and they create
missing parents. A caller that wants to replace deletes first, so a destructive
step is never implicit in a call that reads as harmless, and an explorer needs
no parent-directory bookkeeping. Delete moves to the OS trash and rejects where
the platform has none, because a silent permanent delete is the failure the
default exists to prevent; `permanent` is the explicit opt-in. Rejected: a
`create` that overwrites, and a trash fallback that deletes outright.

Documents follow only renames Knot performed. Inferring a rename from a file
that vanishes and one that appears in the same watch batch is a guess that can
attach a document to an unrelated file, so external renames stay deletions.
Deleting never closes a document or asks: the text stays in an open document, so
protected closure and recovery keep working, and prompting belongs to the
caller. Mutations are ungated like reads.

Reference: [URI providers](../architecture/documents-and-persistence.md#uri-providers).

## Workspace ignore policy

One native policy, set by three global settings, decides what `files.list`,
`files.search`, and `files.isIgnored` show. Hidden entries (`.git`,
`.DS_Store`) never appear, so hiding is policy rather than a filter syntax a
caller passes; ignored entries still appear in listings, marked, so the
explorer can dim them, and searches skip them. Defaults match VS Code and Zed.
Both pattern lists use gitignore syntax, so there is no second pattern
language, and repository ignore files follow ripgrep's semantics, so the
[text search](#workspace-text-search) agrees with the explorer and with `rg`.

Evaluation is native so that watching, walking, and listing never call
JavaScript. The walk is native rather than `rg --files` because the policy must
also serve listings and watching, and one classifier keeps all three
consistent. A local fast path over `ignore::WalkBuilder::build_parallel` was
rejected for the same reason: it cannot return ignored entries marked, so it
could serve neither listings nor the [workspace file index](../architecture/documents-and-persistence.md#workspace-file-index), and it would
be a second implementation to keep in agreement with the classifier.
Classifying each directory where it is read, against its resolved rule stack,
closes most of the gap: on a 97,336-file kernel checkout (release build, Apple
Silicon, warm) the walk takes about 0.26 s against 0.11 s for `rg --files`,
where one task classifying every entry took 1.14 s. Settings
replace an extension-contributed rule registration, which waits for a real
consumer, and no API exposes the effective rules, since the classifier reads
repository ignore files itself. The policy is global and tied to the filesystem, not to
workspace roots. Project settings do not reach it, because it is read without a
path.

Reference: [URI providers](../architecture/documents-and-persistence.md#uri-providers),
[settings](../settings.md).

## Workspace text search

Cross-file search runs natively in `knot-model` over the same walk, file index,
and ignore policy as listings, built on ripgrep's library crates
(`grep-searcher`, `grep-regex`) rather than the `rg` binary. Results then
agree with the explorer, nothing is shipped per platform, and buffer find and
the file scanner share one matcher. Wrapping `rg` was rejected: it would apply
its own ignore rules, so hidden and ignored files would need translating into
globs, and it cannot search unsaved buffers.

Files are read by the provider operation `visit_files`, which the local
provider runs on rayon workers, rather than one provider `read` per file. On a
97,390-file kernel checkout (release build, Apple Silicon, 10 cores, warm), one
read per file took 3.5 s because of thread handoffs through the I/O pool.
Each file is searched as a stream, so memory stays flat: reading whole files
peaked at 220–240 MiB, because parallel workers read the kernel's runs of
5–20 MB headers together. Including the first index scan (0.3 s), a literal
search takes 1.3 s and peaks (footprint) at 30 MiB with no match, 35 MiB at 21k
lines, and 50 MiB at the 100k-line cap, most of it the index tree the product
keeps anyway.

Results come in path order, so a reader sees them only append and a capped
result is the same on every run. Holding finished files back until the ones
before them are done costs no measurable time or memory. A directory outside the
index is walked and sorted before it is searched, where overlapping the walk and
the search was about 0.25 s faster (1.06 s against 1.30 s) and peaked 12 MiB
lower, but could not start files in path order. Workspace roots are indexed, so
few searches pay for it. Results agree with `rg --hidden -g '!.git'` except for symlinked files,
which the walk includes. Cold numbers were not taken.

Extensions read a search as an async iterable rather than through a listener:
it is finite and has one reader, which may stop early by leaving its loop.
Listeners stay the form for open-ended events. Leaving a loop takes effect only
between batches, so the `group` option remains the way to cancel a search still
waiting for its first match.

Reference: [workspace text search](../architecture/documents-and-persistence.md#workspace-text-search).

## Workspace file index

Each workspace root has a native in-memory tree, watched recursively, that
answers `files.list` and `files.isIgnored`, and ranks paths for
`files.search`, which returns the best hundred or so and whether more
matched. Go to File searches on every keystroke, so it must not receive a
URI per file. On a synthetic 100,000-file tree (release build, Apple Silicon,
warm) a disk walk costs about 0.12 s; the first index scan costs the same, the
tree takes about 11 MB, and `files.search` takes 2 to 7 ms for typical queries
and 22 ms at worst, measured from JavaScript, where the call adds under a
millisecond to the native time. Entries store a name, kind, and flags, and build URIs when a
query returns them, which cut memory from 42 MB to 11 MB and doubled the time
to enumerate every file. Ranking puts a file whose name matches before one
that matches only through its directories. No kernel checkout was available
locally.

Rejected:

- An index per window: it scans and watches the same folder twice, so indexes
  are shared by root URI and leased.
- Returning every file from the index, as `files.walk` did, or relative
  paths for JavaScript to match: both ship 100k strings per keystroke, and a
  URI string per file costs memory and time before JavaScript reads one.
- Storing each entry's URI, or caching it on first use: a search touches
  every file, so the cache fills and the memory returns.
- A numeric bonus for matches in the last path segment: it needs matcher
  internals and a tuned constant, where ranking by tier does not.
- `list` from disk with only the search from the index: freshness after Knot's own
  mutations comes from updating the index, not from bypassing it.
- A disk fallback or partial answers while the first scan runs: a disk walk
  doubles the I/O, and partial answers break the API's completeness guarantee.
  Queries wait instead, which is never slower than walking.
- Scanning ignored directories lazily, as Zed does for its project panel:
  nothing needs their contents, because searches skip them and listings inside
  them read the disk.
- Reusing an ancestor's index for a nested root: nested roots are rare.
- Snapshots saved between sessions, as JetBrains does: a warm scan of the
  kernel takes a quarter of a second.
- Event kinds from the watcher: re-listing the parent directory says what
  happened, and notify's kinds are unreliable on macOS.

Reference: [workspace file index](../architecture/documents-and-persistence.md#workspace-file-index).

## File watching

Documents and extensions request watches. Only the workspace file index
watches roots, because it keeps a tree to update (see
[workspace file index](#workspace-file-index)); a root watch would otherwise
cost OS watches and wake-ups nobody reads.

Watches start off the foreground, and a consumer reads the current state once
its watch is live. The index waits for the watch before its first scan rather
than scanning at once and again when the watch runs: covering the gap with a
second scan doubles the I/O of every new root to save about 100 ms before the
first query on macOS.

Change detection compares the provider version, then the content, instead of
ignoring events for a time window after Knot's own save: a window drops a real
external write that lands inside it, while an equal version identifies Knot's
own write exactly.

A reload applies a full line diff rather than replacing the text, or replacing
the span between a common prefix and suffix as VS Code and Emacs do. Replacing
the text loses carets, folds, and anchored ranges everywhere; the span still
loses them between two distant hunks, as after `git checkout`. The diff costs
one dependency (`imara-diff`).

A document changed on disk while dirty prompts when it is, or next becomes, the
focused tab, rather than staying silent until save (VS Code) or prompting at
once whichever tab is showing. Silence hides the conflict until it costs a
rejected save; an immediate prompt interrupts work in another tab.

Reference: [detecting external changes](../architecture/documents-and-persistence.md#detecting-external-changes),
[watching](../architecture/documents-and-persistence.md#watching).

## Unsaved-document recovery store

Unsaved text is protected in an application-owned database, independent of
extension health and separate from extension record stores, so a broken package
can never lose text. Retained captures are immutable rows that automatic
protection never overwrites, so a suspended window's text survives later edits
of the live document.

Each capture commits with FULL synchronization before it is accepted, so the
crash-loss window is the capture cadence itself. Deferring durability to save was
rejected: a FULL commit off the foreground is far cheaper than losing text. A
damaged database is preserved and reported rather than replaced.

Reference: [durable recovery](../architecture/documents-and-persistence.md#durable-unsaved-document-recovery).

## Unsaved-document restore and hot exit

A recovered document loads its current resource and applies the text as one
edit, so dirty state comes from the ordinary content comparison and no
revisions, counters, or history are persisted. Keeping the capture-time provider
version means Save on a changed file reaches the conflict prompt rather than
silently clobbering it, as VS Code and Zed do. A live document is never replaced,
so a conflict opens an untitled copy rather than choosing between two texts.
Restoring before launch requests lets them deduplicate deterministically instead
of racing. Leftover snapshots reuse the native picker and prompt rather than a
dedicated recovery UI.

Quit is a hot exit, matching Sublime Text, VS Code, and Zed: without it, the
quit prompt's Don't Save is an explicit discard and recovery would only help
after crashes. A store failure falls back to the prompts, so quit never loses
text silently. Closing a tab or window still prompts, because it is a deliberate
removal rather than leaving the application.

Reference: [durable recovery](../architecture/documents-and-persistence.md#durable-unsaved-document-recovery).

## Retained recovery captures

The application stamps the owner and generates the capture ID, so an extension
cannot name another owner or overwrite a capture. Owning by package identity
rather than lifecycle keeps captures addressable across reload, failure, and
restart, which is what a session needs. Each retain is a new immutable capture
that resolves after its durable commit, which gives sessions the ordering they
need without a separate barrier call.

Orphans are preferred to premature deletion: only the owner's release or the
user's explicit discard removes a capture, and the native listing keeps orphans
inspectable. Release and discard are the same deletion, so the public API
exposes only release.

Reference: [retained captures](../architecture/documents-and-persistence.md#retained-captures).

## Autosave

Three independent settings (`onFocusChange`, `onWindowChange`, `afterDelay`)
rather than one `files.autoSave` enum as in VS Code and Zed, because the
triggers combine freely. Overlays such as the palette and pickers never count
as a focus change, so opening one does not save.

An automatic save skips the save cleanup: trimming as the user switches focus
would remove indentation they just typed, as IntelliJ does, and would add undo
steps they did not make. It raises no notice on a write failure, since repeated
focus changes would repeat it and recovery already keeps the text; an explicit
Save reports the real error.

A document restored from recovery never saves itself until the user saves it
explicitly: restoring shows the text, it does not approve writing it over the
file.

The Git package saves before commit, checkout, pull, push, and stash with no
setting, as IntelliJ does, so repository actions always see saved files.
Saving before any process spawn was rejected: the Git package polls
`git status`, which would save constantly. Save All is an explicit save and
runs the cleanup.

Reference: [automatic saves](../architecture/documents-and-persistence.md#automatic-saves),
[version control](../architecture/version-control.md).

## Trimming modified lines

`files.trimTrailingWhitespace` defaults to `modified`, as in IntelliJ, so a save
does not add noise to files that already had trailing whitespace. The lines
come from the change gutter's hunks, which carry a typed `change`, rather than
from a second diff or from tracking this session's edits: one mechanism, and
the anchored ranges follow later edits. A file with no baseline is not trimmed,
and an untracked file is one added hunk. Edits from the last 150 ms before a
save are not diffed yet; they are almost always on the cursor line, which is
never trimmed. Awaiting a diff before saving was rejected.

Reference: [saving](../architecture/documents-and-persistence.md#saving),
[gutter](../architecture/version-control.md#gutter).
