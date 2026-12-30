# Documents, workspaces, and persistence

Part of the [architecture](../architecture.md). [Decisions](../decisions.md)
records rationale; deferred work lives in the [roadmap](../roadmap.md).

## Document ownership

The application-global `DocumentCollection` strongly owns every open document
and model, deduplicating normalized resource URIs. Each document has a UUID
independent of collection IDs and transport handles. Save As and additional
presentations preserve it; closure/reopening allocates another. A document
restored from automatic recovery keeps its UUID across restart, which is the one
restart guarantee: session records may reference it, and other identities are
restart-local. `BufferRegistry` only maps monotonic transport handles to weak
model references; view selection remains presentation state.

Final document removal explicitly closes the model, invalidates transport access,
and releases contributions and pending changes even if a stale view retains the
entity. The product host removes subscriptions and model observation. Nonfinal
presentation closure and tab transfer keep the shared model open; final-view
coordination belongs to [protected closure](workbench-and-lifecycle.md#workbench-and-protected-closure).

Documents distinguish untitled, destination-associated-but-uncreated, and
persisted state. Untitled cleanliness compares against initial content;
associated-but-uncreated documents remain dirty until saved; persisted documents
compare against their saved content identity. Undo can return to clean content
without making public revisions non-monotonic. Resource identity and provider state never enter `BufferModel` or `knot-core`.

A document's language is a buffer fact shared by every view. The collection
detects it from the resource name and first line when a document enters it
(Open, untitled creation, restore) and when persistence moves it to a new
resource (Save As, a first save), unless the language is explicit; a plain Save
or typing never re-detects. An explicit language is recorded in
[window layouts](workbench-and-lifecycle.md#window-layouts), so it survives hot
exit and project sessions without another store, as are the values scoped to
exactly the document (tab size, soft wrap, extension values); nothing is kept
for documents that are not open. Detection and registration
are described in [languages](editor-and-languages.md#syntax-highlighting-and-languages).

## Opening resources

CLI paths, native Open, and macOS events converge on normalized resource requests.
The shared product operation returns committed document/presentation or workspace
data; native commands and extension handlers independently adapt that result.
Extension file Open constrains resource kind before reading rather than interpreting
a command outcome or looking up focus later.

Admission captures the destination window/pane/exact presentation. Provider work
normalizes and stats asynchronously, then reads and UTF-8-decodes existing files
before changing foreground state. Missing files create dirty destination-associated
documents; native directory Open installs roots. Completion revalidates
caller lifecycle/cancellation, Open generation, native window, and exact
presentation. Later opens, replacement, or transfer reject stale work even if
tab/document IDs are unchanged.

A window reuses its existing tab for an open document or creates an independent
view in the captured pane. Opening from a terminal preserves the terminal.
Untitled creation and presenting a known document use the same destination
admission and return committed document/presentation pairs; neither creates a
headless document lease. Successful operations focus their destination without
resolving application focus again.

## URI providers

`ResourceUri` identifies resources through normalized hierarchical URIs. Providers
own scheme-specific normalization and opaque versions. Only the local provider
converts file URIs to paths; generic workspace, tree, document, and window state
remains path-independent.

The application registry routes normalization, enumeration, versioned read,
no-clobber create, conditional replace, directory creation, rename, copy, delete,
and stat by scheme. Memory and local
providers implement the same typed results/errors. Local writes flush a temporary
sibling, install atomically, and sync the parent directory before reporting
success. Replacement resolves symlinks first, so it rewrites the link's target
and the link survives; it preserves permissions and rejects version mismatch.
Local filesystem I/O runs blocking `std::fs` calls on a small shared pool of
worker threads, off the foreground.

Enumeration skips entries a listing cannot represent: broken symlinks, special
files, and names that are not UTF-8 or contain `\`. Other I/O errors reject the
directory.

Extensions read through `knot.files` (`readText`, `list`, `search`, `searchText`,
`isIgnored`, `stat`), which runs the `knot-model` file operations over the same
unscoped providers off the foreground. Reads see only stored content, never an
open document's buffer, except that `searchText` reads the buffers of documents
with unsaved edits; no entitlement gates them.

`knot.files` also creates files and directories, renames, copies, and deletes
through the same operations, which create missing parents and never overwrite.
A copy stays within one provider and refuses a destination inside its source;
the local provider keeps permissions and copies symlinks as links. `reveal`
shows a local file in the platform's file manager and writes nothing. The
local provider deletes to the operating system's trash through the `trash`
crate unless asked to remove permanently; the memory provider always removes.
Test products give the local provider a scratch directory as its trash, so
tests never touch the user's trash.
After a provider rename succeeds, the foreground moves the open documents at or
under the old URI to the matching new ones
([`DocumentCollection::relocate`](../../crates/knot-model/src/documents.rs)),
and a delete marks them deleted as an external deletion does. Index and watch
listeners learn of the change from the provider watch, as for any other write.
The workspace file index also applies a create, rename, copy, or delete the
application made at once, so a listing right afterwards sees it without waiting
for the watch's coalescing delay.

One native ignore policy, built from `files.hidden`, `files.ignored`, and
`files.respectGitignore` on the foreground and evaluated off it, applies to any
provider because it reads ignore files through the entry's own provider.
Hidden entries are omitted from a listing; ignored ones are returned marked.
Repository files follow ripgrep's semantics: `.ignore` files apply from any
ancestor directory, `.gitignore` files, `.git/info/exclude`, and (for `file`
URIs) the global excludes file only inside a Git repository, and a deeper file
overrides a shallower one. Entries of an ignored or hidden directory are
ignored. A directory whose entries include `.git` is a repository root, so a
walk from above several repositories applies each one's ignore files and
exclude file. A walk visits every file that is neither hidden nor ignored: it
does not enter ignored or hidden directories or follow symlinked directories,
and skips unreadable subdirectories. It reads several directories at once, and
each directory task builds that directory's rules from its parent's and its
own ignore files, then classifies its entries.

### Watching

Providers also watch: `FileSystemProvider::watch` reports changed URIs, or a
rescan when the platform dropped events, until its guard is dropped. The local
provider uses `notify`; the memory provider reports its own writes. A
`knot-model` watch registry, held as an application global, reference-counts
provider watches and reuses one that covers a request: a recursive watch of an
ancestor or the same URI watched alike. It routes each event only to the
subscriptions whose scope contains it, and coalesces over about 100 ms into
batches that name each URI once. A rescan batch names the watched URI itself.

A provider watch may start after it is requested, and reports `Started` once
it runs. The local provider starts and stops `notify` watchers on threads of
their own, since on macOS starting an FSEvents stream waits on `fseventsd` for
about 100 ms and stopping one joins its thread; a start that fails is logged
and the watch stays silent. A subscription becomes live when its provider
watch runs, at once when it shares a running one, and nothing before then is
reported. Each consumer reads the current state once live: the
[file index](#workspace-file-index) scans, a document
[rechecks](#detecting-external-changes), and `files.watch` resolves.
The foreground drops entries `files.hidden` names before a batch reaches its
listener.

`files.watch` subscriptions are owned by the calling lifecycle: disposal and
unload or restart drop them, which releases the provider watch once no other
subscription uses it. Before a batch reaches an extension, the foreground
applies it to the [workspace file index](#workspace-file-index) that covers the
watched URI, so a listener that lists the changed directories never reads
entries the batch already replaced.

### Workspace file index

Every workspace root has a `knot-model` `FileIndex`: an in-memory tree of its
visible and ignored entries, built with the same classifier as the disk
`files::list`, `walk`, and `is_ignored`, which it must agree with. Hidden
entries are not stored, and the contents of an ignored directory are never
scanned. An entry holds a name, kind, and flags; URIs are built when a query
returns them. An application global holds one index per root URI, shared by every
window that shows the root. Each window leases its roots whenever they change, and the last lease to drop releases the index and its recursive watch.
A root whose provider cannot be watched is left unindexed.

The index scans in the background once its watch is live, and queries wait
for that first scan. It
records the `IgnorePolicy` it was built with; a query with another policy
scans again, so a settings change needs no hook. Scans and batches run one
at a time, so a change that lands during a scan is applied to its result.
Watch batches are applied in order after the scan: the indexed parents of changed URIs are listed again and
diffed against the stored entries, a batch that names the root scans again, and
a changed `.gitignore`, `.ignore`, `.git`, or `.git/info/exclude` scans the
affected subtree again. Changes to the global Git excludes file wait for the
next full scan. Once a batch is applied, the index passes it on unchanged to
its subscribers (`files.onIndexChanged`), so a listing that follows it never
reads a stale tree.

`search` offers each visible file's root-relative path to the shared matcher
(`completion.styles`) and keeps the best `limit` in a bounded heap, so only the
returned hits get a URI. A file whose name matches ranks above one that matches
only through its directories; the matcher's style and score then decide, then
the order of the searched directories, then path order. Several directories are
ranked as one search, each hit naming the directory it came from; a directory
the index cannot answer is walked while the others stay indexed. `more` reports
that other files matched. The disk search walks and ranks with the same code.

`list`, `search`, and `is_ignored` return nothing when the index cannot answer,
for a URI outside every root, below an ignored directory, or through a symlink,
and the handlers then read the disk. A nested root has its own index.

Product documents use unscoped providers so user-selected resources need not lie
inside workspace roots. Scoped local providers remain trusted application
boundaries, not sandboxes; symlinks may lead outside the lexical root.

### Workspace text search

`files.searchText` (`crates/knot-model/src/files/text_search.rs`) matches the
lines of the visible files below one or more directories, taking each
directory's files from the file index where it covers a root. Otherwise
`files::walk_batches` walks the whole directory and sorts what it finds before
the search starts. Both give the files in path order, comparing paths segment
by segment, as `FileBatch`es: one directory's URI and consecutive file names,
so a file's URI is built only while it is read. The include and exclude globs
run per batch on paths below the searched directory. The provider's
`visit_files` pulls batches as it needs files, which the local provider's
parallel workers do themselves, and hands each file to a visitor as a reader,
numbered in the order it started. A file that cannot be read is visited too, so
the numbers have no gaps. The visitor reads through a reused per-thread
buffer, so no whole file is held in memory, and scans line by line with
ripgrep's `grep-searcher` through the `FindQuery` that
[buffer find](core-and-buffers.md#text-search) uses, so no match spans lines.
Binary files, recognized by a NUL byte, and unreadable files are skipped.

Files finish in any order, so the search holds a file's lines until every file
before it is done, then hands them to its sink: results arrive in path order
and only append. Once the lines of finished files pass the limit, no new file
starts and the started ones finish. Because files start in path order, a capped
result is exactly the first lines in that order.

The handler collects the text of every open document with unsaved edits on the
foreground, and the scanner searches that text in place of the stored file; a
document whose file the batches do not list is not searched. An open document
with no file, such as an untitled one, is searched from its buffer ahead of the
files, when the filter has no include globs, and its result file carries the
document's identity and title in place of a URI and directory. A result keeps at
most 4,096 bytes of a line and leaves out a match that does not start in them.

Extensions read a search as an async iterable of batches over three operations:
start, next, and close. The extension host keeps each search in a registry
(`src/app/extensions/host/handlers/text_search.rs`) beside its owning lifecycle
until its results are read to the end. The first results are delivered at once,
later ones about every 100 ms, and the end without waiting. Results queue up to
the search's limit, so a slow reader gets larger batches and never blocks a
search thread.

Removing a search from the registry stops it: its reader left the loop, its
lifecycle ended, or a new search of the same extension named the same `group`.
Its provider visit is dropped and its cancellation flag set, which the visitor
checks after each file, and a read still waiting rejects with `Cancelled`.

The Find in Files popup and the results tab of `@knot/search` both show each
batch as it arrives, and search once typing pauses. The popup keeps the
previous query's rows until the first match, or drops them when none is found
shortly. A tab opened from the popup starts with the lines listed there and
searches again unless that search had ended below its limit. While a tab repeats
the search it shows, it keeps the old lines until the new search has found more,
or ends.

## Workspaces and resource trees

Each window retains one `WorkspaceState`, including while empty. It owns ordered
root records and a monotonic generation. Every change replaces the whole ordered
set: duplicates after normalization keep their first position, nested and
overlapping roots are allowed, and retaining a normalized root preserves its ID,
so add, remove, and reorder keep identities. Clear/reinstall allocates another
ID without resetting generation. Invalid replacement preserves existing state.
Removing a root never closes documents.

Folder Open and root replacement address the native window independently of any
selected document. Folder Open installs the folder in a window without roots and
opens a new window for it otherwise; root replacement always edits the target
window. They normalize/stat every proposed directory before one shared
root commit, revalidating caller lifetime, window, Open generation, and root
set generation. Unrelated documents stay open. Results use the committed snapshot.

The public folder picker presents the same native directory prompt one interaction
per window, then normalizes and stats the selected path through providers before
returning a URI. It never commits roots; callers choose whether to open or replace
them. A missing selection rejects `ResourceNotFound` and a file rejects
`ResourceWrongKind`.

Documents open through the application provider independently of root
containment.

## Workspace trust

`knot-model` resolves a folder's trust from decisions stored on normalized
folder URIs: the nearest decided ancestor wins, and a folder with no decided
ancestor is untrusted. `src/app/workspace_trust.rs` persists the decisions as
one versioned record of the state database and fires the trust-change
observation. Every root commit asks about each undecided root through one
prompt per folder, shared by windows and by `workspaces.requestTrust`. The
prompt is the window's [modal](commands.md#modals) with Trust, Don't Trust,
and an "Also trust everything in" checkbox for the parent; it waits while the
window is not the main window or shows another modal. A prompt dropped with
its window resolves false and stores nothing, while Don't Trust, Escape, and
closing the dialog are stored. Workspace: Manage Trusted Folders… lists, changes, and
forgets decisions. Packages read trust with `workspaces.isTrusted` and the
`trustChanged` event, and nothing in the host enforces it.

The Markdown preview creates its page with `remote` only when the document's
folder is trusted, or the document has no folder. In an untrusted folder the
page shows a notice with a Trust folder action that calls `requestTrust`, and
a trust change replaces the page.

## Saving

Save and Save As require a document presentation: a document tab, or an editor
in a composite tab, such as a diff side, whose buffer is a document's. Save captures document/model,
resource, text, content revision, provider version, and persistence generation.
Successful create/conditional replacement records the new provider version and
only the captured content state after revalidating the presentation, native window,
and document. Edits racing I/O therefore remain dirty.

Before capturing, Save and Save As clean up the text through the target's
editor view when the model is editable: `files.trimTrailingWhitespace` trims
the lines the change gutter marks as added or changed (`modified`, the default)
or every line (`all`), never the cursor's, and `files.insertFinalNewline` ends non-empty text
with the buffer's line terminator, both resolved for the document. The cleanup
is one ordinary undo step, so the written text is what the editor shows, Undo
restores it, and the document is dirty again until the next save. Recovery
snapshots never run it.

Save All (`file.save-all`) is an explicit save of every modified document that
has a file, cleaning each up first: through the focused editor showing the
document, which keeps its cursor line, or, when none shows it, over every line
by a temporary editor state with the document's settings.

### Automatic saves

A document saves itself on three triggers, each setting resolved for the
document:

- `files.autoSave.afterDelay` milliseconds without an edit: one trailing timer
  per document, restarted by each commit, off at `0`.
- `files.autoSave.onFocusChange`: Knot-side focus leaves its editor for another
  tab, pane, tool window, terminal, or editor, including the other side of a
  diff. Each window remembers the document of the editor that last had focus
  and compares it whenever the window or workbench changes; a palette, picker,
  or menu holds the comparison until focus returns to the workbench, so
  opening one never saves.
- `files.autoSave.onWindowChange`: a window stops being active, which saves
  every unsaved document in the application.

An automatic save runs the same
write as Save in place but never the cleanup, a prompt, or a notice, so it
never edits what the user is typing. It skips untitled documents, read-only
models, documents marked changed or deleted on disk, documents restored from
recovery until an explicit save, and documents already being saved
automatically. A version conflict leaves the document as it is and a
write failure goes to the log; the document stays unsaved and the next trigger
retries.

Save As uses the native panel, checks application-wide URI ownership, and changes
resource association only after successful I/O. Overwrite consent does not bypass
provider-version checks. Conflicts offer Reload, Save As, and Cancel; Reload also
rejects edits racing its read; it loads the file as a line diff, like the
reload below. While `diff.compareWithSaved` is registered, they also offer Show
Difference, which cancels the save and opens that diff on the document's tab.

### Detecting external changes

While `files.watchDocuments` is on, every persisted document holds a
[watch](#watching) on its parent directory, moved when Save As or a rename
Knot performed changes its resource and released when the setting turns off. An event naming the document's
file or directory, the watch becoming live, and the application becoming active, stat the file and
compare its provider version with the recorded one. Equal versions are Knot's
own save or no change, and the file is not read; otherwise it is read, and a
new version with the saved content only records the version. Otherwise a clean document reloads: a line diff
([`knot_model::reload`](../../crates/knot-model/src/reload.rs)) between the
buffer and the file is applied as one commit, one undo step, and the new
version and revision become the saved state. Only the changed lines are edited,
so carets, folds, and anchored ranges elsewhere stay put. A document edited
while the read was pending is left alone, and so is one a save is writing,
since the read may see the save's own write before the save records its
version.

A document with unsaved changes, or a clean one while `files.autoReload` is off,
is marked changed on disk with the new version instead, and the tab says so.
When the marked document is the focused tab, and when it next becomes one, a
native prompt offers Reload or Keep, once per marked version. Reload loads the
file through the same diff, which Undo takes back; Keep leaves the text and the
recorded version, so the next save reaches the conflict prompt. While
`diff.compareWithSaved` is registered, the prompt also offers Show Difference,
which runs that command on the document's tab and asks again the next time the
document's own tab is focused. The `knot` library names the command and never
depends on the package that provides it. A file that
disappears turns its document into a dirty one associated with the missing file,
shown as deleted, whose save recreates it, so a rename made outside Knot is a
deletion; only a rename Knot performed re-associates a document. Documents associated with a file that
does not exist are watched too, so a file that reappears is marked like any
other change.

## Durable unsaved-document recovery

`app::recovery` owns one application `recovery.sqlite3` beside the tool-layout
store. The database opens lazily off the foreground. One versioned `snapshots`
table holds two retention roles keyed by `(kind, capture_key)`: `automatic` is
the replaceable protection for a live dirty document (one row per document
UUID), and `retained` is an immutable opaque-key checkpoint owned by a suspended
window or another extension owner. Retained rows are never overwritten by
later automatic captures.

Every document is observed through its model from creation, so a commit copies
dirty text on the foreground and serializes it off it. Captures
coalesce through a trailing-edge debounce and fire at least every five seconds
while typing continues. A fired capture is written and committed with `FULL`
synchronization before it is accepted, so the crash-loss window is the cadence
itself. A successful persistence transition re-publishes against the new
baseline or retires the automatic row once the document is clean; final-view
discard removes it, and the quit path drains a capture still inside its debounce
window. A missing, corrupt, or incompatible database is preserved and reported,
never replaced, and failures keep pending work and live document state.

Restore reads the snapshot's resource through its registered provider as the
baseline (empty for untitled documents), then applies the recovered text as one
edit with an empty undo history, so dirty state comes from the ordinary content
comparison. Restore never writes a resource. A deleted persisted file becomes a
dirty destination; a changed file keeps the capture-time provider version, so a
later save reaches the existing conflict prompt. A live document is never
replaced: when another document owns the URI, or a retained capture's document is
open, the text opens as a separate untitled copy, and an automatic snapshot's
protection moves to that copy in one transaction. Automatic restores keep the
document UUID; retained restores allocate a fresh one and leave the capture in
place.

Startup restores every automatic snapshot without a live document, newest per
URI, after config and extension startup and before it restores the
[recorded windows](workbench-and-lifecycle.md#native-window-hot-exit) and opens
queued requests. Restored windows present restored documents by identity, and
queued launch requests deduplicate against both; restored documents that no
window presents open in the first window. Older duplicates and unreadable
baselines remain in the store, and the first window raises a warning notice
whose Recover… action runs File › Recover Unsaved Documents…; an unavailable
store raises a warning without it. Retained
captures are left to their owners and not counted. That native command lists
every leftover automatic snapshot and every retained capture, labelled with its
owner, in the window's transient slot and restores or discards the selection.
None of this depends on the extension host.

Quit does not ask about dirty documents. It captures each one's current text and
drains the store; when every capture commits, the documents stay protected for
the next launch. A failed open, write, or drain makes quit fall back to the
Save / Don't Save / Cancel prompts. Closing a tab or window still prompts.

### Retained captures

Extensions retain captures through the `recovery` namespace. The owner is the
calling lifecycle's canonical identity bound at admission, the same owner that
selects its record database, so it survives reload, restart, and installation
moves; an author supplies only the application-generated capture ID, and a
foreign capture is indistinguishable from a missing one. Retain copies an open
document's text on the foreground, commits a new immutable row off it, and
resolves only after the commit is durable. That is the barrier a session record
commits against: write the record referencing a capture only after retain
resolves, and release the capture it replaced only after the new record is
durable. Each retain allocates a new ID, so an owner may hold several captures of
one document.

Retain also records, for the rest of the session, the capture's owner, document,
and document revision. [Session
replacement](workbench-and-lifecycle.md#session-replacement) validates a final
view's capture against the document's current revision from that record, in
Rust, without reading the store; a capture from an earlier session or an older
revision never satisfies it. Replacement stages a capture and its resource
baseline off the foreground and commits the restored document in its own
foreground turn, then drains automatic recovery for it before resolving.

Retained captures are never removed implicitly: unload, activation failure,
uninstall, and restart keep them, and a cancelled retain may still commit. A
capture its owner no longer references is an orphan. Owners find orphans by
reconciling `recovery.list()` with their own records; users see every retained
capture with its owner in the native listing. Removal happens only through the
owner's release or the user's explicit discard. Restore follows the rules above
and presents the document in the caller's destination; the capture stays in
place until released.

Contracts live in [knot/storage.d.ts](../../crates/knot-host/src/js/knot/storage.d.ts); implementation and
physical schema live in the model's
[recovery.rs](../../crates/knot-model/src/recovery.rs), restore decisions in its
[restore.rs](../../crates/knot-model/src/recovery/restore.rs), and scheduling and
document creation in the application's [recovery.rs](../../src/app/recovery.rs).

## Observation

Creation, final removal, persistence, and root commits signal
[application observation](extension-host.md#application-observation). Content edits
use model commits. Persistence can change resource/title/dirty metadata while
preserving document UUID; observation does not depend on author buffer lookup.
