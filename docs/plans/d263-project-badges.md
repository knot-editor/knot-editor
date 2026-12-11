# D263 — Project badges in Open Recent

Status: 🚧 approved, not started. Source: [roadmap D263](../roadmap.md).

## Outcome

Rows of files and projects show the colored initials badge of the project they
belong to:

- Open Recent's All Projects tab badges every file a project owns, the window's
  own project included; This Project shows none.
- The welcome surface's Recent Projects rows show the project's badge instead
  of a folder icon.
- Bookmarks under **Other**, in the tool window and the picker, show the badge
  of the project owning their file.

## Design

### Which project owns a file: a `projects` contract

Native code knows workspaces (a window's roots) but not projects, which are
remembered workspaces with a name, color, and session owned by
`@knot/projects` ([bundled project registry](../decisions/bundled-packages.md#bundled-project-registry)).
Most files on All Projects belong to projects with no window, so only the
registry can answer. `@knot/projects` publishes a contract (manifest
`contract`):

```ts
projects.owners(uris: string[]) → ({ id, name, badge: { text, color } } | null)[]
```

The owner is the project with the deepest root containing the file; among
projects with that root, the most recently opened. A file under no project has
none. Missing projects still own their files. Consumers list `@knot/projects`
in `optional` and show no badge on `ContractNotFound`. An alternative project
manager replaces the provider by serving the same contract (`client()` binds
the latest registration).

Rejected: storing name and color in the native workspace (it exists only while
a window shows it), and a native registry of root sets filled by the package (a
new native component with one user).

### A badge beside an icon

- **Picker rows**: the badge no longer replaces the icon. A picker option
  `badgeSide: "start" | "end"` (default `"start"`) places every row's badge
  before the icon and label, or after the description, so a picker's rows
  never mix sides.
- **Tree rows**: `TreeItem.pill: { text, color } | null`, painted like the
  picker badge and placed by the same rule (in the icon's slot without an icon,
  after `statusText` with one). Named `pill` because `TreeItem.badge` is the
  existing dot.

## Exclusions

- No badges in Search Everywhere's Files or Buffers tabs, tabs, or the explorer.
- Bookmarks keep their three groups (current file, workspace, other); no
  per-project groups.
- No native knowledge of projects.

## Deferred decisions

None.

## Checkpoints

### 1. 🚧 Picker badge beside an icon

Deliverable: `badgeSide` on `showPicker`; a row with both `icon` and `badge`
paints both, the badge on the picker's side.

Validation: picker view test that badges share the side `badgeSide` names, with
and without an icon.

Review gate: run Projects… (`cmd-alt-o`) and check the badges are unchanged.
Try: Picker badges at start / at end (post-init.js).

**Implementation context:** `picker_row` in `src/app/picker.rs`; `followPicker` arguments in
`src/app/extensions/host/handlers.rs` and `showPicker` in `bootstrap.ts`;
`PickerBadge` in `crates/knot-protocol/src/lib.rs`; `PickerRow.badge` docs in
`crates/knot-host/src/js/knot.d.ts`; badge sentence in
[semantic UI](../architecture/semantic-ui.md#extension-transient-interactions)
("A row's badge … replaces its icon").

**Model:** Sonnet.

### 2. Tree row pill

Deliverable: `TreeItem.pill` through protocol, `knot.d.ts`, and the tree view,
placed by the icon rule.

Validation: tree view tests for a pill with and without an icon, and with
`statusText` and a dot `badge`; protocol round-trip.

Review gate: Try: snippet in post-init.js registering a tree with both kinds of
rows.

**Implementation context:** `TreeItem` in `crates/knot-protocol/src/lib.rs:547`;
`interface TreeItem` in `knot.d.ts`; painting in `src/app/tree_view.rs` near
the `status_text`, decoration badge, and `item.badge` children (~2040–2120);
tests in `src/app/tree_view/tests.rs`; reuse the badge tokens
(`tokens::list::PICKER_BADGE_*`); document in
[ui](../extension-api/ui.md) and [semantic UI](../architecture/semantic-ui.md).

**Model:** Sonnet.

### 3. The `projects` contract

Deliverable: `@knot/projects` serves `owners(uris)` as designed.

Validation: package tests for deepest root, tie by recency, no owner, missing
projects, and batch order; a test that another package serving the same
contract replaces the provider for a consumer.

Review gate: tests only.

**Implementation context:** new `extensions/@knot/projects/src/contract.ts`
mirroring `@knot/bookmarks` and `@knot/search-everywhere` (`defineContract`,
manifest `contract: "dist/contract.js"` in `knot.jsonc`); owner policy as a
pure function in `registry.ts`; `badgeOf` from `picker.ts` (move to
`registry.ts`); serve in `extension.ts`; add the contract to the bundled
contracts table in [packages](../extension-api/packages.md); record the
contract choice in [decisions](../decisions/bundled-packages.md).

**Model:** Sonnet.

### 4. Open Recent badges

Deliverable: All Projects rows carry their owner's badge; This Project rows
carry none.

Validation: search-everywhere tests with a fake `projects` provider: owned,
unowned, and no provider.

Review gate: open a few files in two projects, run Open Recent in All Projects
(`cmd-shift-E`), and switch tabs.

**Implementation context:** `rowOf` and `recentRows` in
`extensions/@knot/search-everywhere/src/openRecent.ts`, which share one row for
both tabs today (`tabs: [PROJECT_TAB.id, ALL_TAB.id]`): split it into a
badged All Projects row and a plain This Project row, checking first that the
picker accepts one ID in disjoint tabs (ask if it does not). Open
the picker with `badgeSide: "end"`. Add
`@knot/projects` to `optional` in `knot.jsonc`; tests in
`extensions/@knot/search-everywhere/test/`. Update Open Recent in
[semantic UI](../architecture/semantic-ui.md).

**Model:** Sonnet.

### 5. Welcome Recent Projects badges

Deliverable: welcome section rows accept a `pill`; Recent Projects sends the
project's badge instead of a folder icon.

Validation: welcome `sections` tests mapping `pill` to `TreeItem.pill`;
`welcomeSection` test in projects.

Review gate: open an empty window and look at Recent Projects.

**Implementation context:** `row` schema in
`extensions/@knot/welcome/src/contract.ts`; mapping in
`extensions/@knot/welcome/src/sections.ts` (~line 66);
`extensions/@knot/projects/src/welcomeSection.ts`; welcome paragraph in
[workbench](../architecture/workbench-and-lifecycle.md).

**Model:** Sonnet.

### 6. Bookmarks badges under Other

Deliverable: in the Other group, file rows of the tool window and bookmark rows
of the picker show the owning project's badge.

Validation: `rows.test.ts` with owners given as data; no badges without a
provider.

Review gate: bookmark lines in two projects, then open the Bookmarks tool
window and the bookmarks picker from one of them.

**Implementation context:** `childRows` and `pickerRows` in
`extensions/@knot/bookmarks/src/rows.ts` take an owner map;
the bookmarks picker opens with `badgeSide: "end"`;
`extension.ts` fetches it from the contract (add `optional` in `knot.jsonc`).
Update the [Bookmarks decision](../decisions/bundled-packages.md#bookmarks)
and its index line in [decisions](../decisions.md), which say grouping waits
for D263.

**Model:** Sonnet.
