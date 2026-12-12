# Git UI polish

Status: 🚧 in progress. Source: a list of Git UI annoyances (busy state, tree
look, branch per repository, commit target, commit controls, slow detection of
outside commits). See [version control](../architecture/version-control.md)
and [semantic UI](../architecture/semantic-ui.md).

## Outcome

- A running Git operation is visible in the Changes view, not only through
  disabled controls: the repository's row shows a spinner and the operation,
  and Commit reads "Committing…" while a commit (and its hooks) runs, however
  it was started.
- The Changes view always shows the repository header, with its branch and
  ahead/behind counts, and its Staged/Unstaged/… groups as collapsible
  section titles, looking as in the [mock](git-ui-polish-changes-mock.html).
- The commit panel always says where the commit goes ("Commit to knot on
  main"), and lets the user switch repository when the window has several.
- The commit options and button look deliberate.
- A commit made in a terminal shows in Knot promptly, or we know why it does
  not.

## Design

- **Collapsible section titles.** A tree `group` item with a
  `collapsibleState` of `expanded` or `collapsed` draws a chevron and toggles
  on click, and is selectable so Left, Right, and Enter work on it; its
  expansion survives invalidations by row ID like any other row's. A group
  with `none` keeps today's behavior (always open, not selectable), so the
  welcome surface is unchanged.
- **Repository row.** Every repository, a lone one included, has a header
  row; several are collapsible, a lone one is not. Its status text is the
  backend's ref label (`⎇ main ↑1↓2`), so it shares the ref item's source. It
  is the place for the per-repository busy state.
- **Busy.** `@knot/git`'s lock reports every locked operation through the
  existing `vcs.busy({ repository, label })`, not only remote operations.
  `@knot/vcs` feeds that one signal to the ref item (as today), the Changes
  view's repository row (spinner and label), and the commit panel (Commit
  disabled, labeled "Committing…" when the label is the commit). The lock
  stays global; only the label is per repository. No Cancel.
- **Commit target.** A controls row above the message editor: a label "Commit
  to **name** on `branch`", plus a repository dropdown when the window
  covers several repositories: a menu under the button, filtered by typing,
  as the breadcrumb dropdown is. Choosing one sets the panel's chosen
  repository, as choosing a file does.
  The placeholder no longer names the repository.
- **Dropdown control.** A `controls` item, not an anchored `showPicker`: the
  options travel with the layout, so the menu opens with no JavaScript round
  trip and needs no way to name the clicked control. The anchored picker is
  the generic version, to build as soon as a native surface needs it too.
- **Commit controls.** Stay checkboxes and a primary button; the look is a
  native styling pass on the `controls` member, driven by screenshots at that
  checkpoint.

## Exclusions

- Committing to several repositories at once (deferred as D280).
- Cancelling a running Git operation.

## Deferred decisions

- The fix for slow detection of outside commits, until checkpoint 6 finds the
  cause.
- The exact controls styling, until the screenshots of checkpoint 5.

## Checkpoints

### 1. Collapsible section titles ✅

Group items honor `collapsibleState`: chevron at the end of the title, click
and keyboard toggling, expansion kept by row ID. Section titles are a
row-height box with a separator line above every title after the first. See
[semantic UI](../architecture/semantic-ui.md) and the
[extension API](../extension-api/ui.md).

### 2. Changes view: repository row and sections ✅

Superseded by 2b for the look.

Deliverables: the repository row is always shown, with the ref label as
status text, refreshed when the ref changes; groups render as collapsible section
titles (`kind: "group"`, expanded by default) with the count and hover
actions. Update `version-control.md`'s Changes view.

Validation: `extensions/@knot/vcs/test/changes.test.ts` for the single-repo
row and its status text; `crates/knot-ext-vcs/tests/vcs/changes.rs` and
`panel.rs` updated for the new row shape.

Review gate: `just check`; open the Changes view on a one-repo and a
two-repo window, collapse Staged, stage a file, and check it stays collapsed.

**Implementation context:** `repositoryItem`, `groupItem`, `loadingItem` in
`extensions/@knot/vcs/src/rows.ts`; the root children and invalidation in
`extensions/@knot/vcs/src/changes.ts`; ref labels from
`extensions/@knot/vcs/src/ref.ts` (invalidate the tree where the ref item is
recomputed).

**Model:** Sonnet.

### Changes view redesign (2b, 2c)

The checkpoint 2 look (uppercase titles, separator lines, tall rows) was
rejected after review in the app; the target is the
[mock](git-ui-polish-changes-mock.html), modelled on Zed, VS Code, and
JetBrains. The user chose its v3 (one repository) and v2 (several):

- A repository header for every repository, one included: bold name and
  chevron at the start, `⎇ branch ↑n↓n` muted in normal weight at the end, on
  a rounded band inset from the panel edges, in its own theme color
  `list.header.background` (set in every bundled theme). Several repositories
  are collapsible and separated by vertical whitespace; a lone one has no
  chevron, its name keeping the chevron's place.
- Section titles bold, in sentence case and normal text color, chevron first,
  the count as a pill that gives way to the hover actions, and no separator
  lines.
- File rows about 26px high, indented under their section; a flat list
  showing the file name with its folder muted beside it as the default
  layout (a file at the root shows no folder), the tree staying behind the
  toggle.
- A per-file-type icon in its own color, the name in plain text color, and
  the status only as the letter at the end, colored. A deleted file's name is
  muted and struck through.

What exists from checkpoint 2: the `header` tree item option (band from the
hover color, room and a line above it), a branch header (`refItem`) for a lone
repository, bold repository name without status color, chevron-first section
titles. The work splits into the native tree (2b) and the extension (2c).

### 2b. Native tree pieces for the redesign ✅

Done: header rows are rounded bands in `list.header.background` with room
above instead of a line; `groupStyle: "bold"` groups have bold sentence-case
titles, indented rows, and a count pill in `list.count.background` that gives
way to their actions; `decorationColor: "badge"` keeps a row's label color;
`TextStyle` has `strikethrough`; descriptions are 12px. `{ file }` icons are
already colored by type. See the [extension API](../extension-api/ui.md) and
[semantic UI](../architecture/semantic-ui.md).

### 2c. Changes view on the new tree pieces ✅

Done: every repository has a header band with `⎇` and its ref, a lone one not
collapsible; groups use the bold title look; the list layout is the default,
the folder following the name; file rows color only the badge, and a deleted
file is struck through. Review also fixed a crash from hover styles that
toggled display (hover-only buttons now render from the pointed row and take
no room otherwise) and kept the badge in place when buttons show. See
[version control](../architecture/version-control.md#changes-view) and
[semantic UI](../architecture/semantic-ui.md).

### 3. Busy state for every Git operation ✅

Done: every operation under `@knot/git`'s lock reports its label through
`vcs.busy`; the Changes view's repository row shows a spinner and the label in
place of the ref, and Commit reads "Committing…" while the panel's own commit
runs (every commit goes through it, so no label matching). A label shows from
when the lock is taken, prompts of the operation included. See
[version control](../architecture/version-control.md#changes-view).

### 4. Commit target header ✅

Done: a header above the message editor reads "Commit to **name** on ref"
(the backend's full ref label, ahead/behind included), refreshed on ref
changes; with several repositories an icon switch opens a centered picker,
which 4b replaced with a dropdown. `controls` labels take styled pieces and
buttons an `icon`. See the [extension API](../extension-api/ui.md) and
[version control](../architecture/version-control.md#commit-panel).

### 4b. Repository dropdown in the commit header ✅

Done: a `dropdown` controls item, an icon button that opens the window's list
dropdown (the breadcrumbs' popup, now shared) on its options under it, or above
it without room below, and runs its command with `choice`. The commit header's
switch is this dropdown, each repository with its ref label and its folder
(`~` for home); the palette command keeps the centered picker. See the
[extension API](../extension-api/ui.md),
[version control](../architecture/version-control.md#commit-panel), and
[decisions](../decisions/semantic-ui.md#breadcrumb-dropdowns).

### 5. Commit controls styling ✅

Done, after variant B of the [mock](git-ui-polish-commit-mock.html): the
commit area is an undivided column under the tree; the message editor is a
framed field (`frame: true`) in list-size text; controls rows use list-size
text with aligned padding; the primary button is native, in the new
`button.primary.*` theme keys, faded while disabled; the header has a
message history button, disabled while the history is empty. A `fit` group
now sizes to its content, controls included. Spacing is still literal per
view; 5b makes it one system. See the [extension API](../extension-api/ui.md)
and [version control](../architecture/version-control.md#commit-panel).

### 5b. One design system for native views

Deliverables: design tokens in `src/app/design_system.rs` for every visual
property native views set: a spacing scale for margins, paddings, and gaps,
a type scale for font sizes and weights, sizes (row and control heights,
icon sizes, radii), and colors only through theme keys, never literal
colors. On top of them, per-component tokens (toolbar, tree rows, controls,
headers, popups, pickers). Every native view uses them in place of literals,
so the same piece looks the same everywhere: the controls row's icon buttons
and the tool window toolbar share one gap and edge padding.

Validation: existing view tests stay green; a test that the controls row's
icon buttons and a toolbar's are spaced alike; a test or lint that fails on
a literal color in `src/app`.

Review gate: `just check`; screenshot comparison of the tool window
toolbars, the Changes view and commit panel, trees, pickers, and the welcome
surface against before.

**Implementation context:** literals passed to `zoom::rems`, `px`, `gap`,
`p*`/`m*`, `h`/`w`, `text_*`/`text_size`, `font_weight`, `rounded`, and
`rgb`/`hsla` across `src/app`; `toolbar_button_face` and the
toolbars in `view_layout.rs`; the tree's frame actions; `view_controls.rs`.

**Model:** Opus.

**Progress:** done: the scales (`space`, `text`, `weight`, `radius`,
`size`, `opacity`) and the `toolbar`, `pill`, `tooltip`, `tabs`, and
`controls` tokens; the toolbar, controls row, and dock header buttons share
one gap and edge padding (the header's ⋮, –, + are now toolbar buttons with
Lucide icons), with its test; gpui shorthand (`px_3()`, `text_xs()`,
`rounded_md()`) converted to the scales; the color lint also catches
`white()`/`black()`, with theme keys for the status badge text and the
window close glyph. Remaining: the literal
`zoom::rems(N)`/`px(N)` sizes, font weights, and opacities per view
(tree, picker, transient, dropdown, completion, keycaps, product chrome,
notifications, editor, terminal, dialogs) into component tokens; docs.

### 6. Investigate slow detection of outside commits

Deliverables: timestamps in the Version Control output (debug-level lines)
for a watch batch arriving in `@knot/git`, `changed` being called, and the
status and ref landing in `@knot/vcs`; a `watch.rs` test committing from
outside while a status pull is in flight, and one committing with a hook that
edits files. Report the cause and add the fix as a new checkpoint.

Validation: the new `watch.rs` tests, which pass once the fix lands.

Review gate: `just check`; the user commits from a terminal with the output
open and reads the timings.

**Implementation context:** `extensions/@knot/git/src/watch.ts` (`matters`,
the listeners, watches ending when the git dir vanishes); pull coalescing in
`extensions/@knot/vcs/src/status.ts` and `extension.ts`'s `changed`; the
native watcher's coalescing in `crates/knot-model/src/watch.rs`.

**Model:** Opus — races between watcher batches, coalesced pulls, and
lifecycle.
