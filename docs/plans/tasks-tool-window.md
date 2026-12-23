# Tasks tool window

Status: checkpoint 1 in review. Builds on [tasks](../extension-api/tasks.md) and
[terminal sessions](../architecture/terminal.md).

## Outcome

Tasks run in their own Tasks tool window, bottom right, one tab per task, with
the running, succeeded, or failed icon on each tab. Shells stay in Terminal,
and documents keep the center to themselves.

## Design

- `@knot/tasks` registers a container, `builtin.tasks`, at `bottomRight` and
  hidden. Its `newTab` is `tasks.run`, so `+`, and showing the window empty,
  open the Run Task picker.
- Defined tasks and typed command lines run there. `define` takes
  `location: "editor"` to run a task in the center instead.
- Running a task again reuses its keyed terminal wherever the user moved it.
  Running a task shows and focuses its tab.
- Split is unavailable on a command terminal in a tool window, since it would
  open a plain shell among the tasks. Split and Move still works, and Split in
  the center is unchanged.
- **A terminal has a home container**: the one it was opened into, else
  Terminal. Outside the center it may live only there. The architecture
  already says so, but `Workbench::allows` accepts any container and Return to
  Tool Window picks the first, which goes wrong once there are two.

Excluded: a task list view, restoring task tabs after a restart, running a
task without focusing it, problem matchers (D301), and detected tasks (D302).

## Checkpoints

### 1. 🚧 Terminals return to their own container

- Keep the home container's stable ID with the terminal's tab. A split's new
  shell inherits it, a restored tab takes the container it is restored in, and
  moves between windows carry it.
- Placement, drags, directional moves, and Return to Tool Window follow it.

**Implementation context:** `Workbench::allows`, `WorkbenchTab`, and
`split_pane_with_terminal` in `crates/knot-model/src/workbench.rs`;
`open_terminal_in_tool` in `workbench/terminals.rs`; `workbench/relocate.rs`
for moves; `return_to_tool_window` in `src/app/product/tool_commands.rs`;
`src/app/window_layout.rs` for restore; `TERMINAL_TOOL_ID` in
`src/app/terminal/mod.rs` is the default home.

**Validation:** model tests with two containers for placement, moves within
and across windows, and splits; app tests for Return to Tool Window and
restore.

**Review gate:** `just check`; review the ownership of the home ID. Nothing
visible changes while Terminal is the only container.

**Model:** Opus, since the placement rule crosses the model, relocation, and
restore.

### 2. No Split on a command terminal in a tool window

- The four Split commands report unavailable there and create no session.
  Drag splits and Split and Move keep working.

**Implementation context:** `split_pane` in `src/app/product.rs`, its callers
`split` in `src/app/product/commands.rs` (which maps failure to
`InvalidTarget`) and `src/app/product/dropdown.rs`; the session knows whether
it runs a command (`CommandSpec` in `src/app/terminal/session.rs`). Mirror the
split tests in `src/app/product/tests/terminal.rs`.

**Validation:** app tests for a command terminal in a container, a command
terminal in the center, a shell in a container, and Split and Move.

**Review gate:** `just check`.

**Model:** Sonnet.

### 3. The Tasks window

- Register the container and its icon, open tasks and typed lines in it, and
  add `location` to `define`.
- Update `docs/extension-api/tasks.md`, `docs/architecture/terminal.md`, and
  the container paragraphs of `docs/architecture/workbench-and-lifecycle.md`.
  Record in `docs/decisions/workbench-and-lifecycle.md` why tasks have their
  own window rather than sharing Terminal or the center, then delete this plan.

**Implementation context:** `extensions/@knot/tasks/src/` (`contract.ts`,
`model.ts` for `Launch`, `extension.ts`); mirror `registerTerminal` in
`extensions/@knot/chrome/src/terminal.ts`. The icon is
`icons.define("tool.builtin.tasks", { lucide: … })`. Keyed reuse is
`reuse_keyed_terminal` in `src/app/product.rs`; check that it shows a hidden
tool window.

**Validation:** package tests for the location of defined tasks, `"editor"`
tasks, and typed lines; an integration test in
`crates/knot-ext-workbench/tests/workbench/tasks.rs` that runs a task into the
window, hides the window, and runs the task again.

**Review gate:** `just check`, then in the app: run a passing and a failing
task beside a shell in Terminal; use `+`; move a task to the center, rerun it,
and return it to Tasks; check the stripe icon.

**Model:** Sonnet.
