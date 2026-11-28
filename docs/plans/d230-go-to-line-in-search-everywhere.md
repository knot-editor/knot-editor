# D230 — Go to Line inside Search Everywhere

Status: 🚧 planned. Source: [roadmap D230](../roadmap.md).

## Outcome

Go to Line becomes a mode of the Search Everywhere picker, and the separate
`@knot/go-to-line` package goes away. The picker's package is renamed
`@knot/search-everywhere`, since it now covers more than files.

- The picker gains a **Line** tab after Actions, present only when the origin
  view has an editor. Its query reads `N`, `N:C`, or `N,C`, with an optional
  leading `:`. Every query change moves the caret there with a centered
  reveal. One row shows the message ("Go to line 12, character 3", or
  "12 of 400 lines" for an empty or unparsable query). The tab's placeholder
  is the current `line:column`.
- A bare `:N` or `:N:C` in **any** tab gives the same live preview and the
  same row in place, without changing the active tab. `text:N` keeps opening
  the chosen buffer or file at line N, without a preview.
- Enter keeps the previewed position. Dismissing the picker restores the
  original view state. So does a query or tab that stops being a location.
- `editor.go-to-line` stays as a command (still bound to ctrl-G in the Knot
  preset, and still the status-bar position item's target). It opens the
  picker on the Line tab, and it reports unavailable when the origin has no
  editor.

## Design

- One shared preview function serves the Line tab and the bare `:N` form.
  `parseLocation`, `columnOffset`, and `columnAt` move over from
  `@knot/go-to-line`, along with the target resolution and message wording.
- `onQuery` calls overlap. Previews therefore run one at a time, and a preview
  whose query is no longer the latest skips its caret move, so an older
  preview never lands after a newer one.
- The picker captures the original view state and the line count once, when
  it opens with an editor. Settlement decides what happens to it: dismissal
  restores the view, and selecting the line row runs the preview again for
  the accepted query, since the accepted text may be newer than the last
  preview.
- The rename keeps the `workspace.*` command names and the `workspace`
  contract name. Only the package ID, its directory, and the references to it
  change.

## Exclusions

- No new picker API. The active tab is never switched by a query, and the
  picker gets no message line, because the line row carries the message.
- Open Recent and the other `workspace.*` commands are unchanged.

## Checkpoints

### 1. Rename `@knot/go-to-file` to `@knot/search-everywhere` ✅

Deliverables: the package directory, manifest name, and display name and
description become Search Everywhere. Every reference follows, including
Vim's contract declaration and dependency. The Rust test module is renamed
to match. Behavior is unchanged.

Implementation context:
- Move `extensions/@knot/go-to-file` to `extensions/@knot/search-everywhere`,
  and update its `knot.jsonc` (name, displayName, description).
- Update `crates/knot-ext-workbench/build.rs`, the bundled package list in
  `crates/knot-app/tests/bundled_packages.rs`, and
  `scripts/extensions/testing/register.mjs`.
- For Vim, update `extensions/@knot/vim/knot.jsonc` (its dependency),
  `extensions/@knot/vim/src/go-to-file.d.ts` (rename the file and the
  `declare module`), the import in `extensions/@knot/vim/src/command-line.ts`,
  and the package lists in `crates/knot-ext-vim/tests/vim/{vim,edit}.rs`.
- Rename `crates/knot-ext-workbench/tests/workbench/go_to_file.rs` to
  `search_everywhere.rs`, and update `main.rs`.
- Update the docs that name the package: `docs/settings.md`,
  `docs/architecture/semantic-ui.md`, `docs/extension-api/packages.md`, and
  `docs/decisions/bundled-packages.md`.

Validation: `just check`, which runs the package TypeScript tests and the
workbench and Vim Rust tests.

Review gate: confirm the new name in the extension report and that the Vim
command line still lists files.

### 2. Line mode in Search Everywhere

Deliverables: the Line tab, the bare `:N` live preview in every tab, and
`editor.go-to-line` registered by `@knot/search-everywhere` opening the Line
tab. `@knot/go-to-line` is deleted. A `Try:` personal-config command set
exercises the mode in the real app.

Implementation context:
- `extensions/@knot/search-everywhere/src/searchEverywhere.ts`: add the Line
  tab when `hasEditor`, give the line row the message label, preview inside
  `rows` for the Line tab and for a jump query, restore on dismissal and on a
  non-location query, and replace the select-time `goToLine` for the jump row
  with keeping the preview. Keep `goToLine` for `text:N`. `parseQuery`'s jump
  form must accept a column (`:N:C`).
- Move `extensions/@knot/go-to-line/src/location.ts` and its tests into the
  package as `src/location.ts` and `test/location.test.ts`, and port the
  preview behaviors of `go-to-line/test/extension.test.ts` into the package's
  `test/extension.test.ts`. Those behaviors are clamping, the message
  wording, restore on dismiss, out-of-order previews, and unavailable without
  an editor.
- `extensions/@knot/search-everywhere/src/extension.ts`: register
  `editor.go-to-line` (title "Go to Line…"), starting the picker with
  `{ tab: "line" }`, the same way `goToFile` does.
- Delete `extensions/@knot/go-to-line`, remove it from
  `crates/knot-ext-workbench/build.rs` and `crates/knot-app/tests/bundled_packages.rs`,
  and fold `tests/workbench/go_to_line.rs` (ctrl-G previews and keeps a line)
  into `search_everywhere.rs`. Add one Rust test that `:N` in the Files tab
  previews, and that dismissing restores. The ctrl-G binding in
  `src/app/commands/keymaps/presets.rs` and the chrome status item need no
  change.
- Docs: rewrite "Go to Line and the editor handle" and the `:N` sentence of
  "Search Everywhere" in `docs/decisions/bundled-packages.md` (with its index
  entry in `docs/decisions.md`), the Go to Line sentence in
  `docs/architecture/editor-and-languages.md`, the Search Everywhere paragraph
  in `docs/architecture/semantic-ui.md`, and `docs/settings.md`'s package
  list. Mark D230 done in the roadmap and delete this plan.
- Commit with a `Release-note:` trailer.

Validation: `just check`.

Review gate: in the real app, ctrl-G on the Line tab and `:N` from cmd-P both
preview while typing, Enter keeps the position, Escape restores it, and the
status-bar position item opens the Line tab.

## Deferred

None.
