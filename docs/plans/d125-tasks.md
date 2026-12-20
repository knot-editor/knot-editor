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

### 1. Callbacks in contracts 🚧

Contracts carry only JSON, so a task's command functions and `define`'s
disposable cannot cross one. This checkpoint adds `s.callback(argument,
result)` and `s.disposable()` to the contract schema: a function or a disposable
the sender passes or returns arrives as a function the receiver calls back
through the host, validated like a method call, owned by the sender's lifecycle.
Deliverables: the schema kinds and their types, host-side handle brokering
with per-lifecycle grants, the fake host's support, and the docs
(`docs/architecture/extension-host.md`, the extension contracts decision).
Validation: model tests for the schema and the grants; JS tests for the
marshalling; a product test where a provider runs a consumer's function and
the consumer's disposable ends it, and where a restarted consumer's callback
rejects.
Review gate: `just check`.
**Model:** Opus.

### 2. Tasks package with personal-config tasks

Deliverables: the `@knot/tasks` package; the `tasks` contract with `define`
returning a disposable; Run Task as a picker over the defined tasks; running a
task in its own reused terminal; Rerun Last Task.
Validation: package tests for the task model, context resolution, `folder`
filtering, and terminal reuse; a Rust test that the bundled package loads.
Review gate: `just check`; Try: commands in post-init.js that define a task
with a function command; run it and run it again; Rerun Last Task.
**Implementation context:** mirror `extensions/@knot/project-settings` for the
package layout and tests; add it to `crates/knot-ext-workbench/build.rs`.
Contracts use `serve` and `client()` (`docs/architecture/extension-host.md`).
Running goes through `terminals.open` with the terminal command options, and the
picker through `showPicker` (`crates/knot-host/src/js/knot.d.ts`).
**Model:** Sonnet.

### 3. Ad-hoc commands with history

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

### 4. Folder config lifecycle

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

### 5. Folder-scoped tasks and docs

Deliverables: the lifecycle exposes its root to the file; tasks a folder file
defines are scoped to it; Run Task lists them only under that root. Docs:
`docs/architecture/extension-host.md` (the folder config lifecycle),
`docs/settings.md` or a new tasks section, the decisions for tasks and folder
config, and removal of D125 and of this plan.
Validation: package tests for scoping; a product test where two roots each
define a "build" task.
Review gate: `just check`; two windows on fixture projects, each showing only
its own tasks.
**Implementation context:** the root API follows from checkpoint 4's
lifecycle; filtering reuses the `folder` field from checkpoint 2.
**Model:** Sonnet.
