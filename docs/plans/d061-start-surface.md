# D061 — Start surface in the empty center

Status: 🚧 approved, not started. Source: [roadmap D061](../roadmap.md).
Checkpoints 4 and 5 use optional package dependencies (`optional` in the
manifest).

## Outcome

An empty center shows a start surface instead of a blank area: recent
projects, recent files of the window's roots, and common commands with their
key bindings. Arrow keys, Enter, clicks, Find, and Vim motions work on it. It
keeps the empty center's behavior: it takes focus while no pane has it, a new
document or terminal replaces it, and dropped tabs and files land as today.

## Design

### Native: a package layout in the empty center

The only native change is generic. A package registers a view whose content is
`layout` and whose placement is the empty center. It is not a tool window: it
has no stripe button, slot, or remembered visibility. The application builds a
`LayoutView` per window, which `update` changes in every window or in one, with
the same retention for later windows as layout tool windows. While a window's
center is empty, it renders that `LayoutView` instead of the blank surface. At
most one empty-center view is registered at a time, and a second registration
is refused. With none, the center stays blank.

Layout views already report their own command target (the focused leaf), so
line actions and keys work there as in layout tool windows, and no tab is
needed.

Rejected alternatives:
- A web view drawn by a package. It is too heavy for an empty center, and it
  complicates focus and drops.
- A VS Code–style Welcome tab. It must be closed, while the empty center goes
  away by itself.
- A native start surface with a native commands list. It would make the core
  a special surface.

### `@knot/start`

A new bundled package in `knot-ext-workbench` owns the surface: one read-only
Markdown buffer per window (`buffers.create`), with a heading per section and a
line action per row, rebuilt when the window's roots or a section change. It
owns the section contract and two settings:

- `start.commands`: the command names of the Commands section, which `start`
  contributes itself. They are shown with their bindings through
  `commands.list`.
- `start.sections`: section order. Unlisted sections follow the listed ones.

### Section contract

The contract follows `@knot/vcs`'s backend pattern. A provider announces a
section ID through `start`'s client contract and serves
`sectionContract(id)`. `start` pulls rows from it per window. A row is a label,
a detail, a command, and its arguments. A failed call drops that section, which
also covers a provider that unloaded. Providers depend on `@knot/start`
optionally, so disabling `start` disables nothing else.

- **Recent Files**: `@knot/search-everywhere`, which owns the recent-files
  history, limited to the window's roots as in Open Recent.
- **Recent Projects**: `@knot/projects`.

## Exclusions

- Empty panes inside a split. The surface only shows when the whole center is
  empty.
- Vim's `ctrl-w n`. It becomes a split with a new untitled document (D277),
  independent of this item.
- A `projects` contract beyond the section: nothing else needs one yet.

## Deferred decisions

- Row limits per section and the default `start.commands` list. Picked in
  checkpoint 3 and checkpoint 4 from how the surface looks.
- Whether the surface shows a title or an empty-state line when every section
  is empty.

## Checkpoints

### 1. Empty-center view registration 🚧

API shape: `placement: { location: "emptyCenter" }` on a layout view; a
second one rejects with `EmptyCenterInUse`, and `show`, `hide`, `focus`,
`toggle`, and `setBadge` do nothing for it.

Deliverables: the `emptyCenter` placement for layout views in the API, the
per-window `LayoutView` with `update` routing and retention, refusal of a
second registration, and lifecycle teardown. Nothing renders it yet.

Validation: Rust tests that cover registration, update to all windows and to
one, retention for a window created later, refusal of a second registration,
and teardown on package restart.

Review gate: `just check`, and a read of the API typings.

**Implementation context:** API typings in `crates/knot-host/src/js/knot.d.ts`
(`ViewPlacement`, `ViewContent`, `ViewContribution`, and the views `update`
doc). Registration and update handling in
`src/app/extensions/host/handlers.rs` and `src/app/extensions/host.rs`.
Layout views are built in `src/app/product/tools.rs`
(`update_layout_view`, `ExtensionView::Layout`), mirrored here without the
tool-window slot. Tests mirror `src/app/product/tests/layout_tool.rs`.

**Model:** Opus. It adds per-window, lifecycle-owned state beside tool
windows.

### 2. Rendering and focus in the empty center

Deliverables: the empty center renders the registered `LayoutView`. Focus
goes to its focused leaf wherever it goes to the empty center today, and the
view keeps its state across center emptying and filling. Tab and file drops
and opening documents or terminals behave as on the blank surface.

Validation: product tests for focus after the last tab closes and in a fresh
window, keys and line actions reaching the layout's editor, a drop onto the
surface opening a pane, and the blank surface without a registration.

Review gate: `just check`, then try it with a Try: layout in `post-init.js`
that registers an empty-center view with a read-only buffer: close every tab,
check focus, Enter on a line, and drop a tab onto it.

**Implementation context:** `src/app/product/render.rs` (the `empty-center`
element, `empty_focus`, `empty_center_drag_geometry`). Focus handoff lives
where `empty_focus` is used (four sites in `src/app`). Resource and tab drops
are tested in `src/app/product/tests/resource_drop.rs` and
`src/app/product/tab_drag/cross_window_tests.rs`. Line actions in
`src/app/product/tests/line_actions.rs`.

**Model:** Opus. Focus routing and its invariants for fresh and emptied
centers.

### 3. `@knot/start` with the Commands section

Deliverables: the bundled package, registered in
`crates/knot-ext-workbench/build.rs`. It shows the per-window Markdown buffer
in the empty center, with the Commands section from `start.commands` and the
`start.sections` ordering in place. Rows run their command.

Validation: TS unit tests for the buffer text and line actions built from
sections and settings. A Rust integration test that an empty window shows the
surface and Enter runs a command.

Review gate: `just check`, then open an empty window, run a command from the
surface, and change `start.commands` in the settings.

**Implementation context:** mirror a package such as
`extensions/@knot/search-everywhere` (manifest `knot.jsonc`, `src/`, `test/`).
Read-only buffers with line actions: `buffers.create` and `setText` in
`knot.d.ts`, and their use in `extensions/@knot/search`. Integration tests go
in `crates/knot-ext-workbench/tests/workbench/` as `start.rs`, registered in
`main.rs`.

**Model:** Sonnet.

### 4. Section contract and Recent Files

Uses `optional` dependencies.

Deliverables: `start`'s contract module with the announce call and
`sectionContract(id)`, per-window row pulls, and dropping a section whose call
fails. `@knot/search-everywhere` optionally depends on `start` and serves
Recent Files for the window's roots.

Validation: TS tests in `start` for section merging, ordering, and failure,
with a test provider. TS tests in search-everywhere for the rows. An
integration test that a recently opened file shows on the surface and Enter
opens it.

Review gate: `just check`, then open and close a few files and check the
surface lists them. Disable `@knot/start` and check Search Everywhere still
works.

**Implementation context:** mirror `extensions/@knot/vcs/src/contract.ts`
(`backendContract(id)`, the announce call) and its consumer in
`extensions/@knot/vcs/src/repositories.ts`. Recent files come from
`recentFiles` in `extensions/@knot/search-everywhere/src/recent.ts`, whose
contract module is already declared in its `knot.jsonc`.

**Model:** Sonnet.

### 5. Recent Projects

Uses `optional` dependencies.

Deliverables: `@knot/projects` optionally depends on `start` and serves Recent
Projects: projects other than the window's own, by recency. A row opens the
project as the picker's Enter does. Projects whose folders are gone are left
out. Documentation: the start surface in the architecture references and the
choices in the decisions. Remove this plan and the roadmap item.

Validation: TS tests in projects for the rows. An integration test that
opening a recent project from the surface replaces the window's session.

Review gate: `just check`, then switch between two projects, close every tab,
and open the other project from the surface.

**Implementation context:** the project registry and recency in
`extensions/@knot/projects/src/registry.ts` and the picker's rows and open
action in `src/picker.ts` and `src/switch.ts`. The package has no contract
module yet: add one to its `knot.jsonc` only if serving `start`'s section
needs it. Docs: `docs/architecture/workbench-and-lifecycle.md` (the empty
center paragraph) and `docs/decisions/workbench-and-lifecycle.md`.

**Model:** Sonnet.
