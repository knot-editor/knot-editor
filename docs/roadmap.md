# Roadmap

Everything Knot has not built yet: known bugs, architectural work and technical
debt, and features. Completed work lives in the
[architecture](architecture.md) references and [decisions](decisions.md).

Every item has the same shape:

- **Title** with its stable `D###` identifier, or `B###` for bugs. IDs are
  never renumbered or reused; a new item takes the next unused ID.
- **Depends on** lists the unfinished items that must be complete, or designed
  together with this one, before it. Finished items are not listed.
- **Description** says what is missing today and when it becomes worth doing,
  then what to build.

The next unused ID is **D272**, and for bugs **B004**; take it for a new item and bump this line.

Each section is ordered so that an item comes after the items it depends on,
wherever the sections allow it. Items with no dependencies are ordered by
priority. [Next up](#next-up) orders the work to do next across all sections;
an item there is worth doing in that order, whatever its own trigger says. An
item marked 🚧 has a plan under [plans/](plans/).

Knot has no users, so every current command, binding, setting, surface, API,
and stored format may be redesigned or removed, with no migration or
compatibility path. Descriptions name current behavior only as a starting
point.

## Next up

- B003 — VCS and Git test reliability.
- D244 — Complete bundled languages.
- D251 — Transient banners.
- vsc-fixes
- D269 — Move Line keeps anchors on the moved text.
- D247 — Changes inside a line.
- B002 - Opening a file reads it twice.
- D253 — Leaner text search memory.
- D259 — Close the small-file typing gap.
- D270 — Detect the indentation width.
- D021 — Web view surface for packages.
- D271 — Markdown preview.
- D243 — Git languages and Knot as the git editor.
- D088 — VS Code keymap preset; the other presets are not needed for launch.
- D061 — Start surface in the empty center.
- D166 — Guided personal configuration.

Remove an item from this list when it is done or dropped.

## Working an item

Before implementing an item, draft its plan with the `/brainstorm-plan` skill:
it analyzes the item in its own session and writes the design in
`docs/plans/d###-<slug>.md`, however small the item is. Mark the item 🚧
with a link to the plan, and keep design detail out of this file. Remove the
item once its durable behavior lives in the architecture references and
decisions, and remove its plan with it. Reports under [reports/](reports/)
hold the analyses that support some items.

## Bugs

- **B001 — Explorer rename test flakes under load**
  - Depends on: none
  - Description: `explorer::rename_selects_the_stem_and_open_documents_follow`
    fails about once in 1,000 runs under heavy load (40 parallel runs of the
    test binary beside 100 `yes > /dev/null` processes): the "docs already
    exists here" message never appears after renaming `src` to `docs`. A
    suspected cause, not confirmed: renaming an open file reveals it twice,
    and the later reveal can reselect `NOTES.md` after the test clicks `src`,
    so F2 renames the wrong row. Print the edited row when the wait times
    out, and stress until it fails.

- **B002 — Opening a file reads it twice**
  - Depends on: none
  - Description: Launching into a file reads it from disk twice, the second
    read 7–28 ms after the first (the `file read` milestone under
    `KNOT_LOG=knot::perf=info`), and the 10 MB file was read a third time
    about 4 s later ([report](reports/performance.md#startup)). Find which
    paths read it again and read it once.

- **B003 — VCS and Git test reliability** 🚧
  - Depends on: none
  - Description: The `knot-ext-vcs` tests keep flapping on CI, most recently
    `git::stage_file_stages_an_unsaved_edit_and_an_untracked_file`. Fix the
    product race and silent no-ops behind them, isolate and share the tests'
    git setup, make waits report what they saw, move `@knot/vcs` behavior
    tests to a fake backend, find the flapper's cause, then audit the other
    suites for the same patterns ([plan](plans/b003-vcs-test-reliability.md)).

## Architecture and technical debt

- **D259 — Close the small-file typing gap**
  - Depends on: none
  - Description: Typing in a small file takes about 57 ms from key to frame,
    against 25–32 ms in Zed, Sublime Text, and VS Code
    ([report](reports/performance.md#typing-latency)). The main thread is done
    about 25 ms after the key, so the rest is in presenting the frame;
    gpui's display link frame latency is ruled out. Find where it goes
    (the frames shown after each key, the Metal layer setup) and fix it,
    measuring with `just perf-latency`.

- **D265 — Faster highlighting of a minified file**
  - Depends on: none
  - Description: The 5 MB single-line fixture from `just perf-fixtures`
    shows its first frame at 0.87 s, but its highlighting reaches the screen
    only at 3.3 s, about 1.45 s after the `first parse done` milestone, and
    Knot holds 630–790 MB, against 2.2 s and 1.5 GB in Zed and 1.2 s for the
    10 MB file ([report](reports/performance.md#next-to-the-other-editors)).
    Profile the gap between parse and paint and where the memory goes, with
    `just perf-open-knot` and samply, and fix what stands out.

- **D264 — Finish the performance measurements**
  - Depends on: none
  - Description: The [performance report](reports/performance.md) lacks
    scrolling and find in the large files, file-picker queries and Git status
    on the kernel, typing in the minified file, Sublime Text and VS Code with
    a small file or none, and a working day's session (memory and typing
    latency at its start and end, and what grows between). Measure them with
    `just perf-open` and `just perf-latency` (`page` for scrolling; type into
    the find bar or picker for queries) and rank what stands out.

- **D257 — Measure the global allocator on Linux**
  - Depends on: none
  - Description: Knot uses the system allocator. On macOS mimalloc showed no
    gain on the [benchmarks](reports/benchmarks.md#global-allocator), so it
    isn't adopted. glibc malloc fragments and holds memory on Linux, which a
    long-running editor with many buffers, isolates, and terminal frames could
    feel. Repeat the comparison on Linux, temporarily setting mimalloc as the
    `#[global_allocator]` in the benches, and measure resident memory after
    many open and close cycles. Adopt it in `knot-app` only if the gain is
    measurable. V8 and libghostty-vt allocate natively, so the Rust allocator
    doesn't affect them.

- **D253 — Leaner text search memory**
  - Depends on: none
  - Description: A text search over a 97,000-file kernel checkout peaks at
    130–185 MiB, against 13 MiB for `rg`: the walk holds every entry with
    its full URI, and every matching line is collected before results return.
    Measure where it goes with `just grep-bench` and shrink it, for example by
    walking and searching in one pass and keeping paths relative.

- **D252 — Rethink how document events reach their consumers**
  - Depends on: none
  - Description: The document collection observes each document's model once
    and calls recovery and autosave directly from that callback, while
    application observation is a separate signal and each consumer keeps its
    own per-document state and removal hook. Consumers are added by editing
    the collection, and the callback fires on every buffer notification, not
    only text commits. This is clumsy; find a design where a consumer
    declares what it needs (text commits, persistence, removal) in one place.

## Features

### Workspace, projects, and files

- **D263 — Project badges in Open Recent**
  - Depends on: none
  - Description: Rows of the All Projects tab should carry the colored badge
    of the project their file belongs to. A picker row can show an icon or a
    badge but not both, and `search-everywhere` has no way to tell which
    project owns a file; both need to be added. Bookmarks group by the
    window's roots until then, and should group by project with it.

- **D222 — HTTP client for extensions**
  - Depends on: none
  - Description: Extensions have no network access. Do it when a package needs
    one: a `fetch`-shaped HTTP client gated by a `network` entitlement through
    the existing entitlement declarations and startup consent.

- **D089 — Project-local settings**
  - Depends on: none
  - Description: Settings read from a file in the repository, attached to
    folders rather than to projects, because a folder may belong to several
    projects. Add the settings store's `path` scope fact with its glob syntax
    and path normalization. Decide the file's location and format (declarative
    data or code), and whether settings for one particular root set live in
    the `@knot/projects` record. Workspace trust (D124) stays deferred, so
    project settings must not run code until it exists.

- **D254 — Replace across files**
  - Depends on: none
  - Description: Cross-file search finds matches but cannot change them. Add
    a replacement to a search: preview the changes in the results tab, apply
    them to every matching file or to chosen ones as one undoable step per
    document, open documents included, with regex replacement templates as
    buffer find has them.

- **D255 — Context lines in search results**
  - Depends on: none
  - Description: A results tab shows only the matching lines. Show a few lines
    around each match, as Zed's excerpts do, with each file's syntax
    highlighting, and merge nearby matches into one excerpt.

- **D256 — Spike a preview pane in the search popup**
  - Depends on: none
  - Description: The Find in Files popup lists matching lines with no
    surrounding code. Prototype a pane beside or under its rows that shows the
    highlighted match in its file, as JetBrains' Find in Files does, and
    decide whether it reads well in Knot's popup before building it properly.

- **D124 — Workspace trust**
  - Depends on: D089
  - Description: Project-local settings start as data that runs no code, and
    nothing else executes on behalf of a repository. Do it when project
    settings, tasks (D125), or language servers would run code or commands from
    an opened repository, and before D125 runs repository-defined commands:
    decide, as VS Code's workspace trust and Neovim's `exrc` trust database do,
    how a folder becomes trusted, what an untrusted folder disables, and where
    grants are stored, reusing the entitlement grant storage if it fits.

- **D090 — EditorConfig support**
  - Depends on: D089
  - Description: `.editorconfig` files need the `path` scope fact; file
    watching exists (`files.watch`). Do it once D089 is complete, or when daily
    use hits a project that relies on `.editorconfig`: a bundled package finds
    the files above each opened document, turns each section into a
    `path`-glob scope, and writes them from the root down to the nearest file,
    so last-write-wins reproduces EditorConfig's rule that the nearest file
    takes precedence.

- **D184 — Document-scoped settings survive hot exit**
  - Depends on: none
  - Description: Values scoped to a document end with it, and a window layout
    records only a document's explicit language. After quit and relaunch a
    restored document keeps its language but loses its own `editor.tabSize` and
    `editor.softWrap`. Do it when daily use resets a document's tab size or
    wrapping on relaunch: record a document tab's document-scoped setting
    values in the window layout and write them back on restore, as the explicit
    language is, so nothing is kept for documents that are not open.

- **D166 — Guided personal configuration**
  - Depends on: none
  - Description: A new user gets no hint that Knot is customized through
    personal config and extensions. Do it before Knot is offered to other
    users: on first launch, create an `AGENTS.md` in the user config folder
    that tells coding agents how to customize Knot, and present that folder as
    a special built-in project so it is one click away.

- **D061 — Start surface in the empty center**
  - Depends on: none
  - Description: An empty center paints a blank surface that opens documents
    and takes drops, but lists nothing. When a start surface (recent projects
    and files, common commands) is selected, draw it in the empty center,
    keeping its focus and drop behavior. It lists the recent files and the
    recent projects, which needs a `projects` contract that `@knot/projects`
    provides. Vim's `ctrl-w n` waits for it.

- **D205 — Drag tree rows to other apps**
  - Depends on: none
  - Description: Tree rows drag only within Knot and the editor. Finder, mail clients, and
    other apps take nothing from them. Do it when daily use wants to hand an
    explorer file to another app: start a native OS drag carrying the row's
    `resource` as a file when the pointer leaves the window, and decide
    whether that drag copies or moves.

- **D177 — Multi-select in trees**
  - Depends on: none
  - Description: Contributed trees select one row, so explorer actions apply to
    one item. Do it when daily use wants bulk delete, copy, or move: let trees
    select several rows, return them from the selected-item API, and apply
    explorer actions to all of them.

- **D006 — File drag and drop**
  - Depends on: none
  - Description: Open and Save As establish workspace-independent documents
    first. Do it when platform interaction becomes a selected product slice.

### Extension platform and language tooling

- **D250 — Command availability for the palette**
  - Depends on: none
  - Description: A command reports itself unavailable only when it runs, so
    the palette lists every command whatever the focused editor or file, such as
    Stage File and Unstage File on an unchanged file. Add a `when`-style
    condition that extensions set, such as context keys that a command
    registration names, so the palette and keymaps skip commands whose
    condition is false, and move commands that check availability by
    throwing onto it. Also hide Remove Folder from Workspace… and Make
    Primary Folder… unless the window has more than one root. The busy
    blocking of [version control fixes](plans/vcs-fixes.md) waits on it.

- **D268 — Quit callback for packages**
  - Depends on: none
  - Description: Quit stops storage admission synchronously and runs no
    JavaScript afterwards, so a package cannot write state or clean up as Knot
    quits: the Bookmarks package loses up to two seconds of position changes
    in documents with unsaved edits, and a package that started a language
    server cannot ask it to exit gracefully. Add a bounded quit phase before
    storage stops, with an extension API such as `application.onWillQuit`
    whose handlers may write storage and run for a short, fixed time, then
    use it in `@knot/bookmarks` to flush its record.

- **D251 — Transient banners**
  - Depends on: none
  - Description: Extensions have notifications for what needs attention, and
    nothing lighter for the outcome of a command such as "Nothing to stage."
    Add a short-lived banner (a status-bar or editor-bottom message with no
    history, no stacking, and no actions) with an extension API such as
    `workbench.showMessage`, and use it for no-op results. Routine successes
    stay silent, since their effect is visible.

- **D226 — Optional package dependencies**
  - Depends on: none
  - Description: A package that imports another's contract must list it in
    `requires`, so the dependency loads first and a missing one blocks the
    consumer. Some consumers only enhance themselves when a provider exists,
    such as Vim's file completion or a feature that uses `@knot/vcs` when
    present. Add an optional dependency kind whose import still resolves, with
    a client that rejects while no provider is served.

- **D242 — Shared libraries between packages**
  - Depends on: none
  - Description: Bundled packages share code by compiling shared source from
    `extensions/lib` into each one, and third parties have only their own
    bundlers. Build real shared libraries as soon as packages really need them:
    a library module that consumers import by package name, evaluated in their
    isolate, with emitted declarations instead of hand-restated types.

- **D200 — Progress reporting**
  - Depends on: none
  - Description: A long-running task has no non-blocking way to show progress.
    Scanning the workspace file index takes about ten seconds on a very large
    project, and language-server indexing (D067) will too. Add a progress handle
    with a title, optional percentage, and cancellation, presented alongside
    notifications, with the file index scan as its first consumer.
    Deliver cancellation through the handle to the task that holds it.

- **D145 — Virtual text and inlay hints**
  - Depends on: none
  - Description: Decoration styles exist, but extensions still cannot draw
    virtual text or inlay hints. Do it before D067 needs inlay hints or
    diagnostic text, or blame (D217) needs annotations: design them against a
    real language server, as inline virtual text.

- **D115 — Lifecycle hooks and native command overrides**
  - Depends on: none
  - Description: Extensions observe document and window changes after they
    commit. They cannot run before save, wrap or replace a native command, or
    react to a language change in time to affect it. Do it when format on save,
    an LSP client (D067), or a workflow that needs to customize a native
    command is selected, and before format on save in D067: add awaited hooks
    at a few named points (before save first) and a way to wrap a native
    command, with a bounded wait so a slow hook cannot block saving. The save
    pipeline it hooks into exists.

- **D067 — Language servers and semantic tokens**
  - Depends on: D145, D200, D115
  - Description: No language client exists. The syntax highlighting work
    prepared for one: LSP language IDs, `Send` text snapshots, a highlight
    vocabulary that semantic token types and modifiers map onto, and a
    semantic-token paint layer above syntax. Do it when daily editing needs
    diagnostics, navigation, hover, or semantic highlighting: decide whether
    the client is native or an extension (if an extension that spawns servers,
    it needs the `process` entitlement), define a whole-range semantic-token contribution that
    scales to file-sized token counts unlike per-item anchored contributions,
    and connect diagnostics to decorations. Completion arrives over the existing
    `completion` contract. It needs
    D145 for inlay hints and diagnostic text, hover uses editor popovers, and
    format on save builds on D115. Decide whether word candidates become a
    fallback group used only when language providers return nothing, as in VS
    Code and Zed; map LSP's `InsertReplaceEdit` onto the Enter and Tab ranges;
    and add commit characters, documentation panels, snippets, and richer
    edits to the completion contract. AI inline suggestions are a separate item
    (D239).

- **D239 — Inline suggestions (AI)**
  - Depends on: D145
  - Description: The `completion` contract answers once per request, so slow
    or streamed suggestions need a separate Knot-defined contract. A provider
    would stream multi-line results, cancel as the user types, and show them
    as virtual text (D145), accepted with their own keys rather than the
    list's. Do it when an AI provider is wanted: decide the streaming shape,
    how an accepted suggestion records for undo, and how it coexists with the
    completion list.

- **D125 — Tasks and run configurations**
  - Depends on: D089, D124
  - Description: No investigation yet. VS Code and Zed read `tasks.json`, Emacs
    has `compile` and `project-compile`, and Neovim has `:make` and plugins. Do
    it when running builds, tests, or scripts from a terminal becomes friction
    in daily use: investigate what a task is (a command line, a working
    directory, environment, and output handling), where definitions live
    (project-local settings or a separate file), whether output goes to a
    terminal or a generated text view with clickable locations (D027), and
    whether it ships as a bundled extension over process spawning. It comes
    with or after workspace trust.

- **D027 — Interactive generated text views**
  - Depends on: none
  - Description: A package's read-only buffer shown in a composite is a
    generated view whose lines run commands on Enter or a click
    ([generated text](architecture/semantic-ui.md#generated-text)). The
    magit-style parts remain: actions on ranges finer than a line and several
    per line (stage a hunk, expand a section), sections that fold and expand
    in place, and keys other than Enter bound to the line under the caret. Do
    it when a concrete workflow such as a Git status view needs them.

- **D180 — Modal surface for informational views**
  - Depends on: none
  - Description: Transient surfaces are only a picker and a text input, so
    `Knot: About` shows its version and commit as picker rows. A modal surface
    needs its own view, focus handling, and key routing, and the abort command
    must learn to dismiss it. Do it when a second informational view is needed
    (a changelog or a "what's new" panel), or the picker About proves
    confusing: add the modal surface, adjust abort, and move About onto it.

- **D021 — Web view surface for packages**
  - Depends on: none
  - Description: Packages can show only editors and trees, so content that
    needs a browser engine (rendered Markdown with Mermaid diagrams and raw
    HTML, D271) has no surface. Add a web view that knows nothing of the
    content: a system web view as a composite leaf, with HTML and an
    asynchronous message channel between the page and its package, a
    sandbox (content security policy, blocked navigation, link clicks as
    package events), and loading of package assets and resource URIs. gpui
    cannot embed native views, so start with a spike on a platform view over
    the window: gpui overlays painting under it, focus and key routing into
    Knot's keymap, and following splits, tab switches, and hidden panes.

- **D019 — Quotas, backpressure, slow-consumer policy, and timeouts**
  - Depends on: none
  - Description: Correct policy depends on observed extension workloads. Do it
    with or before D067, whose language servers are the first workload that
    can affect responsiveness or resource use.

- **D224 — Improve entitlement management window**
  - Depends on: none
  - Description: Managing entitlements is a transient picker with one row per
    installed package: a state word, no per-entitlement detail, an immediate
    toggle with no confirmation, and no view of bundled grants. Revisit it
    when more entitlement kinds (D222) make the decision heavier or real users
    hit it: per-entitlement states, confirmations, and a persistent surface.

- **D065 — Runtime grammar loading**
  - Depends on: none
  - Description: A fixed tree-sitter grammar set is compiled into the binary;
    languages register by native grammar name, so an installed package cannot
    add a grammar Knot does not ship. Do it when a user needs a language
    outside the bundled set: load WASM grammars on the V8 that already hosts
    extensions, and let a registration ship its grammar. Tree-sitter's own wasm
    store is built on wasmtime, which would add a second engine, and native
    grammar libraries are ruled out, so this needs a Knot-owned store backend
    over V8's WASM API: it provides the grammar's lex functions and external
    scanner, which the native parser calls on every lex step, so start with a
    spike that measures per-token call overhead and isolate ownership on
    background parse threads. SQL, whose bundled grammar costs 13.5 MB of the
    binary, is the first grammar to move. C and C++, no longer bundled, return as the
    example third-party language package.

### Version control

These build on [version control](architecture/version-control.md).

- **D217 — Blame**
  - Depends on: D145
  - Description: Nothing shows who last changed a line and in which commit.
    Show blame through
    the provider, as end-of-line annotations on the current line or as a
    gutter column for the whole file, with the commit's details on hover.

- **D218 — Log, graph, and file history**
  - Depends on: none
  - Description: There is no view of a repository's history. A log view of commits with the
    branch graph, each commit's changed files opening in the diff view, and
    the same view filtered to one file's history across renames.

- **D219 — Merge conflict resolution**
  - Depends on: none
  - Description: Conflicted files show only their markers. List conflicted files, accept ours,
    theirs, or both per conflict from the editor, and a three-way merge view
    built on composite views.

- **D234 — Next hunk across files**
  - Depends on: none
  - Description: Next and previous difference wrap within the open diff. From
    a diff opened out of the Changes view, continue into the next or previous
    changed file after the last or first hunk, as IntelliJ does.

- **D232 — Multi-file diff view**
  - Depends on: none
  - Description: Changes can only be read one file per tab. Do it when
    reviewing a set of changes file by file becomes the bottleneck, as before
    committing or in a commit's details (D218): one scrollable tab showing
    the diffs of all changed files, each collapsible, with navigation between
    files and hunks, as Zed's project diff and VS Code's multi-diff editor do.

- **D235 — Move hunks between diff sides**
  - Depends on: none
  - Description: A diff shows the differences but cannot act on them: with
    Compare with Saved or a file changed on disk (D174), taking one hunk from
    the other side means retyping it. Add commands that apply the hunk at the
    caret from one side to the other, into whichever side is an editable
    document, as an ordinary undoable edit that refreshes the diff; then
    controls on the hunks themselves, as IntelliJ's gutter arrows do. Shares
    the hunk model with D219.

- **D247 — Changes inside a line**
  - Depends on: none
  - Description: Diffs and the hunk popup band whole lines, so a one-character
    fix shows the entire line as changed. Highlight the changed characters
    within each modified line pair, on both sides of a diff, in inline blocks,
    and in the hunk popup, with stronger `diff.*` background colors, computed
    natively alongside the line diff.

- **D248 — Stage selected lines**
  - Depends on: none
  - Description: Stage Hunk and Unstage Hunk act on a whole hunk, so splitting
    one hunk across commits means editing the file. Do it when that comes up in
    daily committing: stage or unstage only the lines the selection covers, from
    the editor and from a file's diff, as JetBrains and VS Code do.

- **D249 — Staged changes only**
  - Depends on: none
  - Description: A file's diff compares the working copy with the last commit
    or the staged text; nothing shows the last commit against the staged text
    alone. Do it when reviewing exactly what a commit will contain needs more
    than dimmed staged hunks: a third base, both sides read-only.

### Package manager

- **D101 — Package manager** 🚧
  - Depends on: none
  - Description: Extension installation becomes an inspectable
    application-owned lifecycle: a lockfile, local archives, installs from git
    links, version-constrained dependencies, a manager surface, and updates
    with pinning and rollback. Git links replace a package registry, so
    publishing is a push and discoverability is a website; consent stays with
    entitlement grants. It promotes D033 and covers D101–D106; the
    [plan](plans/package-manager.md) holds the design and phases. Left for
    later, each when installs outgrow "trust this link": signing and verified
    publishers (D107), a hosted registry with in-editor search (D108), and
    private repositories, SSH or token credentials, and per-project package
    sets, which also need D089 (D116).

### Editing and languages

- **D269 — Move Line keeps anchors on the moved text**
  - Depends on: none
  - Description: Move Line Up/Down swaps lines by deleting the neighbouring
    line and reinserting its text, so anything anchored there loses it: a
    bookmark on the line above is dropped by Move Up, and one on the line
    below lands on the moved block's last line with Move Down (or is dropped
    at the end of the file). Add a buffer edit that moves text, like
    IntelliJ's `moveText`, so anchored ranges travel with it, and report the
    move in `BufferChange` so the bookmarks package's `follow` maps its spans
    the same way.

- **D088 — VS Code, Zed, IntelliJ, and Sublime keymap presets**
  - Depends on: none
  - Description: Map each editor's default bindings onto Knot's commands, per
    platform, once the command set is stable. Commands with no equivalent stay
    unbound. Add a test that every preset binding names a registered command,
    and a Select Keymap Preset picker. Decide whether first launch asks for a
    preset.

- **D243 — Git languages and Knot as the git editor**
  - Depends on: none
  - Description: Git's own files open as plain text, and Knot can't be
    `GIT_EDITOR` because the launcher doesn't wait for the file to close.
    Register `gitcommit` (`COMMIT_EDITMSG`, `MERGE_MSG`, `TAG_EDITMSG`),
    `git_rebase` (`git-rebase-todo`), `git_config` (`.gitconfig`,
    `.gitmodules`), `gitignore` (`.gitignore`), `gitattributes`, and `diff`
    (`diff`, `patch`) with nvim-treesitter queries and editing data, and add
    `knot --wait`, which returns once the opened tabs close. Detection matches
    base names, so `.git/config` and `.git/info/exclude` need a path claim or
    stay unclaimed. Not every grammar has a crate that links against our
    tree-sitter; start by choosing a source per grammar, vendoring generated
    parsers into a Knot grammar crate where needed.

- **D244 — Complete bundled languages** 🚧
  - Depends on: none
  - Description: Bring every bundled language to full support (highlights,
    editing data, indents, folds, symbols), add Make, Dockerfile, just, INI,
    C, C++, Lua, Ruby, Kotlin, and Swift, give languages setting defaults, and
    settle the SQL grammar's size. Plan:
    [d244-complete-bundled-languages](plans/d244-complete-bundled-languages.md).

- **D131 — Richer language editing data**
  - Depends on: none
  - Description: Language editing configuration carries comment tokens, one
    block comment style, and bracket pairs. Comment continuation on Enter
    (`///`, `*` inside a block comment), VS Code's `onEnterRules`, per-language
    word characters, and a second block comment style (Pascal's `{ }` and
    `(* *)`) are not modelled. Do it when writing doc comments, word selection
    in a language with unusual identifiers (CSS `-`, Lisp), or a bundled
    language with two block comment styles needs them: extend the same
    registration rather than adding a parallel one. XML and HTML have no tag
    auto-closing (inserting `</name>` after typing `>`) or linked renaming of
    the matching tag; both are native editing behavior over the syntax tree,
    not bracket data.

- **D266 — Spell checking**
  - Depends on: none
  - Description: Knot has no spell checker. Do it when misspelled words in
    comments and prose become friction: check only the regions a language
    marks, with nvim-treesitter's `@spell` and `@nospell` captures as the
    model (comments and prose strings checked; URLs and identifiers not),
    and decide where the dictionary comes from, how a word is added or
    ignored, and whether Markdown text and plain text files are checked in
    full. The bundled queries omit `@spell` today, so adding it is part of
    the item.

- **D271 — Markdown preview**
  - Depends on: D021
  - Description: Markdown files have no rendered preview. Add one to
    `@knot/language-markdown` on the D021 web view: a composite with the
    source editor beside the preview, updated as the buffer changes, with
    Mermaid diagrams, raw HTML, local images, links that open files or the
    system browser, and scrolling kept in step with the source.

- **D270 — Detect the indentation width**
  - Depends on: none
  - Description: Indentation detection only chooses tabs or spaces, so a file
    indented with two spaces still indents by `editor.tabSize` (4 by default)
    on Enter, Tab, and reindent, which is common and annoying. Detect the unit
    width from the document's indentation steps, as VS Code does, write it as
    a document value alongside the style, and decide how a document with no
    clear width falls back to the language and global settings.

- **D135 — Reindent pasted text**
  - Depends on: none
  - Description: Lines are indented from the syntax tree on Enter, while typing
    a closer, and through Reindent Selected Lines and Reindent Buffer. Pasted
    lines keep the indentation they had where they were copied from. Do it when
    pasting code between different nesting depths needs a Reindent Selected
    Lines afterwards often enough to be friction: decide, as Zed's auto-indent
    on paste and VS Code's `editor.autoIndentOnPaste` do, whether to reindent
    every pasted line from the query or shift the block by the first line's
    change and keep its relative indentation, how pasting inside strings and
    comments behaves, and whether it needs a setting to turn it off.

- **D149 — Line ending facts and conversion**
  - Depends on: none
  - Description: Newlines take the buffer's first line terminator (see
    [core and buffers](architecture/core-and-buffers.md)), derived from the
    text, and nothing reports or changes it. The status bar ships without a
    line-ending item. Do it when a CRLF/LF workflow needs to see or convert a
    file's endings, or mixed endings cause trouble: decide whether the ending
    stays derived or becomes stored document state that can report mixed, add
    it to `DocumentInfo` as `documentChanged`, convert every terminator in one
    undo step, and add a status bar item (click: LF or CRLF). Keep it
    consistent with the final-newline insertion on save, which uses
    `line_ending()`.

- **D142 — Multiple and rectangular selections**
  - Depends on: none
  - Description: The editor handle and views hold one selection. Vim's
    visual-block mode, multi-cursor editing, and rectangular selection need
    several, and each edit across them is a bulk edit. Do it when visual-block
    mode or multi-cursor editing is selected: let views and the editor handle
    hold an ordered selection set, with rectangular selection as one way to
    create it, and apply edits across the set as one batch. Decide then whether
    `ctrl-v` in Vim's normal mode stays native paste or starts visual-block
    mode.

- **D144 — Syntax-tree queries and text objects**
  - Depends on: none
  - Description: The `folds` queries serve folding only. Extensions cannot
    query the syntax tree, and there are no `textobjects` queries, so Vim's
    `if`, `ac`, and `ia`, structural selection expansion, and tree-based
    motions, and Vim's `it` and `at`, cannot be built. Do it when daily Vim use misses tree-sitter text
    objects, or structural selection is selected: add per-language
    `textobjects` queries beside `folds` and `indents`, and expose node queries
    through the extension API without exposing tree-sitter objects.

- **D147 — Key contexts on non-editor views**
  - Depends on: none
  - Description: Extensions set key contexts on editor views only. Terminals,
    the explorer, and contributed tree views resolve bindings by view
    kind alone. Do it when a consumer needs a modal tree, terminal, or
    contributed view, such as Vim keys in the explorer: extend the same
    lifecycle-owned contexts and fact-count resolution to that view.

- **D246 — Render whitespace**
  - Depends on: none
  - Description: Editors draw spaces and tabs as blank space, so trailing
    whitespace, mixed indentation, and whitespace-only diff changes are
    invisible. Do it when that hides a real problem in daily editing: an
    `editor.renderWhitespace` setting (`none`, `trailing`, `all`) that paints a
    dimmed dot for each space and an arrow for each tab in a theme color, with
    a command to toggle it, and the same in diff editors.

### Vim mode

The bundled Vim mode is built on generic editor primitives, so a Helix or
Kakoune mode could use them too. The
[extensibility report](reports/extensibility.md) lists the gaps that remain.

- **D201 — Preview replacement results**
  - Depends on: none
  - Description: Vim's `:s` and Find's Replace change text without showing the
    result first; the user sees it only after the edit and undoes a wrong
    pattern. Missing: a live preview of what a replacement would produce while
    the pattern and replacement are typed, as Neovim's `inccommand` shows for
    `:s`, and the same for the Find bar's Replace. Do it when wrong
    substitutions cost daily editing time: compute the replaced text from
    `buffer.find` matches and the translated replacement, show it as
    decorations or a generated text surface without touching the buffer, and
    decide whether the preview needs a native expansion primitive so that it
    matches what `replace` would write.

- **D208 — Vim pane swap and rotate**
  - Depends on: none
  - Description: `ctrl-w x`, `r`, and `R` swap and rotate panes, which the
    workbench has no commands for. Do it when daily Vim use reaches for one:
    add the layout operations to the workbench in `knot-model`, expose them
    as commands, and bind the keys in the Vim package.

- **D223 — Vim replays that follow focus**
  - Depends on: none
  - Description: `.`, counted inserts, and macros replay an editor recording
    through the Vim package, and a replay targets the editor that started it:
    a macro stops when focus leaves that editor, because the package cannot
    observe focus changes while the replaying command awaits. In Vim a
    replay continues in whichever editor a recorded key moves focus to, so a macro
    can split, switch windows, or jump to another file and continue there.
    Do it when daily Vim use records a macro that crosses editors: listeners run during
    the replay, so follow focus changes in the
    package and retarget the remaining keys, stopping when focus leaves
    editors altogether.

### Terminal

- **D191 — Faster libghostty-vt builds**
  - Depends on: none
  - Description: The release archives are built for a baseline CPU. The
    Windows archive also has no SIMD, because MSVC has no tool that hides
    the simdutf and Highway symbols V8 links in other versions; macOS and
    Linux keep SIMD with only the `ghostty_*` API exported. Do it when
    terminal throughput matters: enable SIMD on Windows, for example by
    linking the DLL or a symbol-hiding step that works on COFF, and raise
    the CPU baseline per target, with runtime dispatch where the baseline
    must stay low.

- **D192 — Terminals that run a command**
  - Depends on: none
  - Description: `terminals.open` always starts the login shell, so an
    extension or personal configuration cannot open a terminal that runs a
    given program, and manual review commands can only tell the user what to
    type. Do it when an extension needs to run a program in a terminal, or
    when review commands should start their fixtures directly: add a command
    and arguments to the terminal options, run instead of the shell, and
    define how restart and exit treat such a terminal.

- **D042 — Additional terminal link destinations**
  - Depends on: none
  - Description: Only explicit and detected HTTP(S) destinations are supported.
    Arbitrary URI handlers and filesystem-path links require an opening policy.
    Do it when a concrete workflow needs file navigation or another URI scheme.

- **D039 — Shell integration**
  - Depends on: none
  - Description: Ordinary terminal input and output cover current shell
    workflows. Do it when daily use requires command boundaries or exit status:
    select supported shells and integration setup, and give the semantic
    prompts (OSC 133) that libghostty already parses a product contract.

### Platforms, accessibility, and website

- **D035 — macOS distribution**
  - Depends on: none
  - Description: Local `Knot.app` builds and the unsigned nightly cask cover
    dogfooding without release credentials. Do it when Knot is ready to run on
    other Macs: choose a release artifact, then add Developer ID signing,
    hardened runtime validation for V8, notarization, and an install/update
    path.

- **D238 — Crash and log capture for bug reports**
  - Depends on: none
  - Description: When Knot crashes or misbehaves on another machine, the user
    has nothing to attach to an issue. Do it before the public launch
    ([plan](plans/launch.md)): keep a rotating log file, record panics and
    crashes with a backtrace, and add a command that reveals them or opens a
    prefilled GitHub issue. Nothing is sent anywhere automatically.

- **D188 — Good Windows citizen**
  - Depends on: none
  - Description: `knot.exe` is a console-subsystem program so that the command
    line launcher can print `--help`, errors, and exit codes, but starting it
    from Explorer or the Start menu also opens a console window. Do it before
    Knot is offered to Windows users: keep a console entry for the terminal (as
    VS Code's `code.cmd` wrapper does) and launch the editor itself without a
    console.

- **D189 — Windows installer**
  - Depends on: D188
  - Description: Windows has no release artifact; users run a built `knot.exe`
    and put it on the `PATH` with the palette install command. Do it when Knot
    is ready to run on other Windows machines: choose an installer format with
    a per-user install location, an "Add to PATH" option, file associations,
    and an update path.

- **D190 — Linux installer**
  - Depends on: none
  - Description: Linux has no release artifact; users run a built binary and
    link it into `~/.local/bin` with the palette install command. Do it when
    Knot is ready to run on other Linux machines: choose the package formats,
    ship `knot` on the `PATH`, a desktop entry and icon, and an update path.

- **D168 — Website screenshots and documentation** 🚧
  - Depends on: none
  - Description: The landing page has no screenshot, and the user-facing docs
    (extension guide, settings reference) are readable only on GitHub. The
    [website plan](plans/website.md) covers screenshots on the landing page and
    a generated documentation section covering getting started, configuration,
    the extension guide, and a feature tour.

- **D167 — Website blog and newsletter**
  - Depends on: D168, D035
  - Description: The website plan covers screenshots and documentation only. A
    blog and a newsletter need a publishing workflow, a feed, and a subscriber
    service, and have nothing to announce before the first release. Do it when
    Knot approaches a first release (D035): choose a static blog under
    `website/` with an RSS feed, and a newsletter provider that keeps
    subscriber data out of the repository.

## Lower priority

Items worth having that no current workflow needs. They follow the same shape
and may move into a section above when daily use asks for them.

- **D107 — Package signing and verified publishers**
  - Depends on: D101
  - Description: Installs from a git link trust the URL alone. Add keys, a
    signature format, verified publishers, and a way for a source to vouch for
    content. Do it when installs are common enough that "trust this URL" is not
    a sufficient story.

- **D108 — Hosted package registry**
  - Depends on: D101
  - Description: Packages are discovered on a website and installed from git
    links. Add an artifact index, upload and publication, accounts, and
    in-editor search. Do it if git installs prove too risky or awkward, or if
    discoverability in the editor is worth owning a server.

- **D116 — Private package sources and per-project package sets**
  - Depends on: D101, D089
  - Description: Installs cover public git links only. Add private
    repositories, SSH or token credentials in a platform keychain,
    filesystem-path sources, and per-project package sets. Each is a separate
    consent and storage problem. Do it when installs outgrow public links.

- **D206 — Remaining Ex commands**
  - Depends on: none
  - Description: The Ex line covers files, buffers, windows, line ranges, and
    `:sort`, but `:g` and `:v`, `:normal`, `/pat/` and `?pat?` addresses and `;`
    between addresses, `:reg` and `:jumps` (generated read-only tabs with
    line actions, as `:marks` is), `:map` and its variants, `:command`, `:!cmd`, `:r`, range filters,
    `:cd`, `:h`, `:&`, `:pu`, `:sort` with a pattern, and Vim buffer numbers in
    `:b` and `:bd` are missing. `:normal` and `:g` with a normal-mode command
    need replaying keys through the mode, as macros do, and `:g` and `:v` can
    reuse the search patterns of `@knot/vim`. Do it when daily Vim use reaches
    for one of them: add it inside the Vim package over existing primitives, or
    add the missing generic primitive first.

- **D194 — Preserve-case replacement**
  - Depends on: none
  - Description: Replace inserts its text as typed. Do it when replacing
    identifiers across case styles becomes common: add a preserve-case toggle
    to the Replace bar that adapts each replacement to its match's case, as VS
    Code's and IntelliJ's do.

- **D195 — Multi-line Find and Replace fields**
  - Depends on: none
  - Description: Find bar fields are single-line, so a multi-line query or
    replacement is typed as `\n` in regex mode. Do it when that is too awkward
    in daily use: let bar fields grow to several lines, and seed the query from
    a multi-line selection.

- **D157 — Indent width separate from tab width**
  - Depends on: none
  - Description: `editor.tabSize` sets both how wide a tab displays and how
    far indentation steps, so Vim's `:set tabstop` and `:set shiftwidth` write
    the same setting. Only mixed styles lose, such as
    GNU-style C that indents by 4 and shows tabs as 8, turning 8 columns of
    indentation into one tab. Do it when real files in such a style need
    editing: add an indent width setting defaulting to the tab size, and carry
    it through indent and outdent, reindent and indent queries, Enter's
    indentation, indentation detection, the conversion commands, the status
    bar's picker, and `DocumentInfo.indentation`.

- **D011 — Remote filesystem providers**
  - Depends on: none
  - Description: The URI boundary is validated with local and memory providers.
    Do it when a specific remote workflow is selected.

- **D016 — Sandboxed workspace roots**
  - Depends on: none
  - Description: Local roots are trusted and intentionally follow symlinks. Do
    it when Knot opens untrusted workspaces under a security boundary.

- **D038 — Remote PTYs**
  - Depends on: none
  - Description: Local interactive sessions cover current terminal workflows.
    Do it when daily use requires remote shells: select transport,
    authentication, and disconnect behavior for a concrete workflow.

- **D057 — Extension and product localization (i18n)**
  - Depends on: none
  - Description: Contributed view titles, tree labels, status text, native
    prompt text, and the bundled registry's own strings are literal English.
    Extensions and personal config can pass arbitrary strings, but there is no
    locale source, message catalog, or lookup for native-owned product text. Do
    it when shipping a second language becomes a product requirement: define
    locale discovery, a catalog format with fallback, which strings are
    extension-owned versus application-owned, contribution-time versus
    call-time resolution, and how native product text such as "Projects"
    reaches the same mechanism.

- **D043 — Persistent terminal sessions**
  - Depends on: none
  - Description: Live local sessions survive view reconstruction, but not
    application exit. Restored terminal tabs start fresh shells in their last
    working directory. Do it when those tabs need their processes or scrollback
    to continue; persistent processes and grid restoration need a separate
    lifecycle contract.

- **D170 — Overlay mode for docked tools**
  - Depends on: none
  - Description: A tool is always docked, resizing the center. IntelliJ's
    "undock" mode slides a tool over the center without resizing it, which
    suits a wide tool opened briefly. Do it when daily use shows tools opened
    briefly and dismissed, where the center reflowing is disruptive: add the
    mode per tool as a placement, with focus loss dismissing it.

- **D012 — Persistent undo and history trees**
  - Depends on: none
  - Description: Session-local linear undo is sufficient for dogfooding. Do it
    when users need edit history across restarts or branching history.
    Byte-offset view state already survives restarts and project switches.

- **D009 — Binary buffers and encoding detection**
  - Depends on: none
  - Description: The first slice explicitly targets UTF-8 text. Do it when a
    concrete file workflow requires non-UTF-8 or binary inspection.

- **D171 — Binary file reads for extensions**
  - Depends on: none
  - Description: `files.readText` is text-only, because no consumer needs
    non-UTF-8 content, and a binary transport would be designed without one.
    Do it when a consumer needs non-UTF-8 file content: add a bytes read beside
    `readText`.

- **D030 — Accessibility bridge**
  - Depends on: none
  - Description: gpui has a public AccessKit bridge (`Element::a11y_role`,
    `write_a11y_info`), and gpui-component's widgets publish roles through it,
    but the editor, trees, terminal, palette, and pickers publish nothing,
    though their semantic state is already retained. Do it when accessibility
    becomes a product priority, or a user needs a screen reader: give each
    native surface its roles and the editor its text and caret, starting from
    the semantic tree state.

- **D196 — Kitty graphics and OSC 52 clipboard in terminals**
  - Depends on: none
  - Description: libghostty parses Kitty graphics, and OSC 52 clipboard access
    has no callback, so Knot draws no inline images and programs cannot write
    the clipboard. Do it when a TUI workflow needs inline images or clipboard
    writes from a remote program: paint the images, and decide when a program
    may read or write the clipboard.

- **D032 — Extension source maps**
  - Depends on: none
  - Description: Built JavaScript loads and reports generated source locations
    without mapping them back to authoring files. Do it when debugging built
    extensions requires errors and stack traces to identify the original source
    locations.

- **D130 — Syntax-scoped language configuration**
  - Depends on: none
  - Description: Editing configuration applies to a whole language, or to an
    injected language's layer. Some constructs need other values inside one
    language: JSX children comment with `{/* */}` rather than `//`, and
    auto-closing may differ inside template strings or attributes. Do it when
    toggle comment or auto-closing inside JSX, or another language's
    sub-context, gets in the way in daily use: add a per-language query that
    names syntax scopes and per-scope overrides of the editing configuration,
    as Zed's `overrides.scm` does.

- **D159 — Trim trailing whitespace on modified lines only**
  - Depends on: none
  - Description: Save trims every line. Trimming only the lines a change
    touched keeps saves from adding noise to the diff of a file that already
    had trailing whitespace, and needs a notion of modified lines that Knot
    lacks. Do it when a VCS or diff layer exists, such as a change gutter or
    diff view: add `"modified"` to the values of `files.trimTrailingWhitespace`
    (`"off"`, `"all"`) and trim only the lines that differ from the baseline.

- **D091 — Settings UI**
  - Depends on: none
  - Description: Settings are set from code. Definitions carry a type, default,
    and description so a UI can be built, but none exists. Do it when
    discovering or changing settings from code becomes the friction in daily
    use: build the UI as an ordinary extension over `settings.define`, `get`,
    `set`, and `observe`. It keeps its choices in extension storage and applies
    them again in `start()`, which beats `pre-init` and loses to `post-init`,
    so it must show when a later write overrides a choice. Also decide whether
    it lists undefined keys that hold values, to help spot typos.

- **D227 — Package unload signal**
  - Depends on: none
  - Description: A package cannot learn that another unloaded or restarted, so
    `@knot/vcs` finds out only when a call to a backend rejects
    `ContractNotFound`, and the gutter marks of a vanished backend stay until
    then. Do it when another package needs to react to a provider leaving
    before its next call: add an observable package lifecycle event to the
    extension API, with its native side, and let `@knot/vcs` drop a backend
    and clear its marks when it fires.
