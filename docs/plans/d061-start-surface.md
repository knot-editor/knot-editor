# D061 — Start surface in the empty center

Status: 🚧 approved, not started. Source: [roadmap D061](../roadmap.md).
Checkpoints 10 and 12 use optional package dependencies (`optional` in the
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

A new bundled package in `knot-ext-workbench` owns the surface: a centered
column with a header of styled labels and one embedded tree per section
(one root group whose label is the section title, one row per entry), rebuilt
when the window's roots or a section change. The look is the agreed HTML mockup
([plain](d061-start-mockup.html), and
[annotated](d061-start-mockup-annotated.html) with which parts are text, tree,
and layout): a large light title, muted uppercase section titles,
icon slot, dimmed detail, keycap chips for bindings, soft row selection. It
owns the section contract and two settings:

- `start.commands`: the command names of the Commands section, which `start`
  contributes itself. They are shown with their bindings through
  `commands.list`.
- `start.sections`: section order. Unlisted sections follow the listed ones.

### Section contract

The contract follows `@knot/vcs`'s backend pattern. A provider announces a
section ID through `start`'s client contract and serves
`sectionContract(id)`. `start` pulls rows from it per window. A row is a label,
a detail, a command, and its arguments, shown as one tree. A failed call drops that section, which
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
  checkpoint 3 and checkpoint 5 from how the surface looks.
- Whether the surface shows a title or an empty-state line when every section
  is empty.

## Checkpoints

### 1. Empty-center view registration ✅

Done: `placement: { location: "emptyCenter" }` on a layout view (see
`ViewPlacement` and `registerView` in `knot.d.ts`); a second one rejects with
`EmptyCenterInUse`, and presentation calls do nothing for it. Each window
holds its `LayoutView` beside its tool windows (`sync_empty_center_view` in
`src/app/product/tools.rs`), not yet rendered. Tests in
`src/app/product/tests/empty_center.rs`. Like layout tool windows, a
re-registration under the same ID before a window syncs keeps that window's
old instance.

### 2. Rendering and focus in the empty center ✅

Done: the empty center paints the registered layout view; see the empty
center paragraph in
[workbench and lifecycle](../architecture/workbench-and-lifecycle.md) and
command capture in [commands](../architecture/commands.md). Escape in a tool
window returns to it. Tests in `src/app/product/tests/empty_center.rs` and
`resource_drop.rs` cover editor members only; trees, controls, and web views
in the empty center go through the same paths untested. The gpui test
platform reports no focus on clicks, so click-to-focus was checked in the
app. 

### 3. `@knot/start` with the Commands section ✅

Done: the bundled `@knot/start` shows a per-window read-only Markdown buffer
in the empty center with the Commands section from `start.commands` and the
`start.sections` order; rows run their command. Tests in
`extensions/@knot/start/test` and
`crates/knot-ext-workbench/tests/workbench/start.rs`. A line action given by
name runs with null arguments, which native commands require. The plain
Markdown text looks bare (raw `#` markers, ragged key column, no icons), so
checkpoint 4 tries a tree layout.

### 4. Layout sizing ✅

The tree layout was tried and rejected: it stretched across the center with
default row styling. The target look is the HTML mockup next to this plan: a
centered column, a styled header, and sections that are trees. Checkpoints 4
to 7 add the generic pieces it needs to layouts, trees, and read-only buffers,
then checkpoint 8 rebuilds `@knot/start`. Other editors give extensions rich
buffers (Emacs text properties, Neovim extmarks, Sublime phantoms) or web
views, never a general element tree, so no new element system.

Done: `maxWidth` on a row or column centers it, and `size: "fit"` on a column
member takes its natural height (see `CompositeSize` and `CompositeGroup` in
`knot.d.ts`). Fit, popover, and zone editors never scroll past their last
line. Tests in `src/app/view_layout.rs`, `src/app/extensions/host/composites.rs`,
and `src/app/product/tests/empty_center.rs`. Fit members stack at the top of
the center: the mockup's top margin has no spacer member yet. The 1px line
between members always shows; checkpoint 6 should let the start surface drop
it.

### 5. Tree navigation ✅

Done: `selectable: false` on a tree row, and `navigation: "continuous"` on a
column (see `TreeItem` and `CompositeGroup` in `knot.d.ts`, and the tree
paragraph in [semantic UI](../architecture/semantic-ui.md)). Arrows cross only
tree members directly in the column: editors, web views, nested groups, and
trees with no selectable row are passed over, so the start header never takes
arrow focus. The tree left behind clears its selection. Tests in
`src/app/tree_view/tests.rs`, `src/app/view_layout.rs`,
`src/app/extensions/host/composites.rs`, and
`src/app/product/tests/empty_center.rs`.

### 6. Tree presentation ✅

A single `style: "launcher"` preset was tried and rejected: extensions need
pieces they can combine, and one meaning must look the same in every tree.
Done, in every tree: groups are spaced uppercase section titles in line with
their rows; rows take `keys` (one chip per key) and `iconColor`; one softer
selection blue, gray in a tree without focus; `density: "comfortable"` on
tree content. `dividers: false` on a row or column drops the lines between
members, and a column of fit members that don't fit scrolls as one page,
revealing the selected row. See `TreeItem`, `TreeDensity`, and `CompositeSize`
in `knot.d.ts` and the tree paragraph in
[semantic UI](../architecture/semantic-ui.md). Tests in
`src/app/tree_view/tests.rs`, `src/app/tree_view/style.rs`, and
`src/app/product/tests/empty_center.rs`. Colors are checked through the
style table only, since the test platform exposes no painted colors.

### 7. Text attributes ✅

Done: editor rows keep one line height, so read-only buffers take no text
size; a title is a control label with a `size`. Decorations take
`fontWeight` and `fontStyle` in place of the `bold` style, tree labels may be
styled pieces, and control labels take a size and the same text style (see
`TextStyle`, `TextPiece`, `Decoration`, `TreeItem`, and
`CompositeControlLabel` in `knot.d.ts`, the tree paragraph in
[semantic UI](../architecture/semantic-ui.md), and controls in
[workbench and lifecycle](../architecture/workbench-and-lifecycle.md)). Tests
in `crates/knot-model/src/theme.rs`, `src/app/editor/tests.rs`,
`src/app/tree_view/tests.rs`, `src/app/extensions/host/engine_tests.rs`, and
`src/app/product/tests/empty_center.rs`; the paint check compares bounds
only.

### 8. `@knot/start` rebuild ✅

Done: `@knot/start` renders a centered continuous column with a large light
title, a muted tagline, and one comfortable tree of sections with key chips
and accent icons. Every default command has an icon, defined by the package
where none is native.

### 9. Layout spacer ✅

Done: a `spacer` layout member, `{ type: "spacer", size }` (see
`CompositeLayoutSpacer` in `knot.d.ts` and the connector paragraph in
[workbench and lifecycle](../architecture/workbench-and-lifecycle.md)). It is
refused with a key, focus, `fit`, in `tabs`, a popover, or a zone. `@knot/start`
uses one for its top margin. A click on the empty center view's blank parts now
focuses its focused view. Tests in `src/app/view_layout.rs`,
`src/app/extensions/host/composites.rs`, and
`src/app/product/tests/empty_center.rs`.

### 10. Section contract and Recent Files 🚧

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

Built: `start`'s `contract.ts` (`start.register({ id, title })`, `start.changed(id)`,
`sectionContract(id).rows({ roots })`); rows are pulled per tree request with
the window's roots, and a window's tree refreshes on `presentationsChanged`
and `workspaceChanged`. Recent Files shows at most `start.rows` rows (default 5). An optional
dependency must be installed, so tests that load `@knot/search-everywhere` also
load `@knot/start`, which puts the surface in their empty center.

**Implementation context:** mirror `extensions/@knot/vcs/src/contract.ts`
(`backendContract(id)`, the announce call) and its consumer in
`extensions/@knot/vcs/src/repositories.ts`. Recent files come from
`recentFiles` in `extensions/@knot/search-everywhere/src/recent.ts`, whose
contract module is already declared in its `knot.jsonc`.

**Model:** Sonnet.

### 11. Rename `@knot/start`

The name reads badly as a settings prefix (`start.commands`, `start.sections`,
`start.rows`) and as a verb. Candidate: `@knot/welcome`, as VS Code and
JetBrains call this screen; agree on the name first.

Deliverables: the package, its directory, contract (`start`), view and command
IDs, settings keys, icon names, and the bundled package list in
`knot-ext-workbench`, plus every reference in the tests, the manifests that
list it in `optional`, the docs, and this plan. No migration of stored
settings.

Validation: `just check`; no remaining occurrence of the old name outside Git
history.

Review gate: launch the app and check the surface still shows, with the
renamed settings in the settings file.

**Model:** Sonnet.

### 12. Recent Projects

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
