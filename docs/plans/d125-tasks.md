# D125 — Tasks and folder config

Status: 🚧 approved, not started. Source: [roadmap D125](../roadmap.md).
Builds on terminals that run a command ([terminal](../architecture/terminal.md)).

## Outcome

Run Task opens a picker of defined tasks and recent ad-hoc command lines.
Choosing one runs it in a terminal tab, reusing that task's terminal, and Rerun
Last Task runs the last one again. Tasks are defined in JavaScript: personal
config defines global tasks, and a trusted workspace root defines its own in
`.knot/init.js`, which gets the whole editor API.

## Design

- **Bundled `@knot/tasks` package**, built on the public API with no native
  task model. It serves a `tasks` provider contract that config code imports
  with `client()`. It also owns the Run Task and Rerun Last Task commands, the
  ad-hoc history, and the reuse of terminals.
- **A task** has a label; a command, given as either a shell line or a program
  with args; a cwd, which defaults to the context's workspace root; and env.
  The command, cwd and env may be functions of a context (active document URI,
  caret line, workspace root, window), so there is no `${var}` syntax. An
  optional `folder` restricts the task to contexts under that folder.
- **Output** goes to a terminal tab opened with the terminal command option, in the
  center area. Running a task again restarts its own terminal when that terminal
  is still open. Clickable locations come from the existing terminal file links.
- **Ad-hoc commands**: typing a line that matches no task runs it at the
  workspace root and records it in a history per root, kept in extension
  storage.
- **Folder config**: `.knot/init.js` at a workspace root, and only at roots,
  with no upward walk. It runs as one manifest-free lifecycle per distinct
  trusted root, shared by every window that holds the root. It loads when the
  root is open and trusted, is torn down when the last window drops the root or
  trust is revoked, and restarts when the file changes. It imports modules
  under `.knot/`, with personal config's containment rules. A failure while
  loading or running it raises a notice, is logged, and tears the lifecycle
  down; that root is not loaded again until its file changes. Trust grants every
  entitlement. The lifecycle exposes its root, and tasks defined with that root
  as `folder` belong to the folder. Other registrations are global while the
  lifecycle is loaded, like any package's.
- `.knot/settings.json` stays declarative and separate. Whether it should share
  one format with personal settings is decided in D290.

## Exclusions

These are on the roadmap: reading `.vscode/tasks.json` (D300); problem matchers
with next-error navigation (D301); auto-detected tasks from package.json,
justfiles and cargo (D302). Left out entirely: task dependencies, groups, a Run
tool window, and gutter runnables.

## Checkpoints

### 1. Callbacks in contracts ✅

Contracts carry functions and disposables as host-brokered handles; see
[extension host](../architecture/extension-host.md#providers) and the
[extension contracts decision](../decisions/extension-host.md#extension-contracts).
Simplifying vcs backends with them is D303.

### 2. Tasks package with personal-config tasks ✅

The bundled `@knot/tasks` package serves the `tasks` contract and owns Run Task
and Rerun Last Task; a task runs in a terminal keyed by its identity. A context
carries the window as an ID string, because a target cannot cross a contract.

### 3. Palette commands that open a list

Deliverables: a command can declare that it opens a list; the palette shows its
row with ›, and → or Enter opens the list in place, answered by the command's
own package, with ← returning to the palette's query and highlight. Run
Task uses it, listing the visible tasks; run from a key or script, it opens the
same list as its own picker. Docs: the palette and commands references.
Validation: tests for the row's marker, opening and returning in the palette,
the provider's rows, and a command run without a palette.
Review gate: `just check`; Cmd+Shift+P, Run Task shows ›, → lists the tasks, ←
goes back.
**Implementation context:** the palette is Search Everywhere's Actions tab
(`extensions/@knot/search-everywhere`); rows that open a list are `opens` with
the picker's `onOpen` (`PickerItem.opens` in `knot.d.ts`), as the Git menu's
Stash… row does (`extensions/@knot/git/src/menu.ts`).
**Design:** a new option on `commands.register`,
`opens: (command: CommandContext) => PickerLevel | Promise<PickerLevel>`, as in
`{ title: "Run Task", opens: (command) => ({ title: "Run Task", items }) }`.
`CommandInfo` gains `opens: boolean`, and the palette marks those rows
`opens: true` (the ›). The palette lives in another isolate, so its `onOpen`
calls a new `commands.open(name)`: native routes it to the owner's isolate,
which runs `opens` with a `CommandContext` captured like a child command's
(the palette's window, editor and resource), and returns the level. The level
is data only: `items`, `sections` and `acceptsQuery`, which `PickerLevel` gains
for checkpoint 4; no `onQuery` or `onHighlight`, and its rows open no further
lists. Choosing a row runs the command with `arguments: { id }`; accepting the
query runs it with `arguments: { query }`. A command with `opens` run with
neither argument (key, script) is handled by the bootstrap: it calls `opens`,
shows the level with `workbench.showPicker`, and calls the handler with the
choice. Handlers therefore only ever receive a choice.
**Model:** Opus. It is a new link between the palette and command providers.

### 4. Ad-hoc commands with history

Deliverables: Run Task accepts a typed line; recent lines are listed per
workspace root, most recent first and deduplicated; Rerun Last Task covers
ad-hoc runs.
Validation: package tests for history ordering, the per-root keys, and the
picker items.
Review gate: `just check`; run two ad-hoc commands in a project, reopen Knot,
and check the history.
**Implementation context:** history goes in `storage`
(`crates/knot-host/src/js/knot.d.ts`); the root comes from the active window's
workspace.
**Model:** Sonnet.

### 5. Folder config lifecycle

Deliverables: discovery and loading of `.knot/init.js` per trusted root,
covering startup, roots added or removed, and trust changes; teardown when the
last window drops the root or trust is revoked; restart on file change;
imports under `.knot/`; a failure raises a notice, logs, and stops the
lifecycle until the file changes.
Validation: product tests for load on a trusted root, no load when untrusted
or undecided, teardown on root removal and on revocation, a shared lifecycle
across two windows, restart after an edit, and a failing file that stays
unloaded until edited.
Review gate: `just check`; a fixture folder whose `.knot/init.js` registers a
command, then open, trust, edit and close it.
**Implementation context:** mirror `src/app/personal_config.rs` (`capture`,
containment) and its loading in `start_product_startup` in
`src/app/extensions/host.rs`, with a fresh `ExtensionLifecycleId` per load.
Trust state lives in `src/app/workspace_trust.rs` and
`crates/knot-model/src/workspace_trust.rs`; the root set comes from the
workbench windows. Teardown goes through the shared lifecycle cleanup, so
registrations and processes die with the lifecycle. The rule for which roots
need a lifecycle (distinct, trusted, open) is a pure function in `knot-model`.
**Model:** Opus. It is a new lifecycle owner with trust and root
reconciliation across windows.

### 6. Folder-scoped tasks and docs

Deliverables: the lifecycle exposes its root to the file; tasks a folder file
defines are scoped to it; Run Task lists them only under that root. Docs:
`docs/architecture/extension-host.md` (the folder config lifecycle),
`docs/settings.md` or a new tasks section, the decisions for tasks and folder
config, and removal of D125 and of this plan.
Validation: package tests for scoping; a product test where two roots each
define a "build" task.
Review gate: `just check`; two windows on fixture projects, each showing only
its own tasks.
**Implementation context:** the root API follows from checkpoint 5's
lifecycle; filtering reuses the `folder` field from checkpoint 2.
**Model:** Sonnet.
