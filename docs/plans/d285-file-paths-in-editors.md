# D285 — File paths in editors as links

Status: 🚧 approved, not started. Source: [roadmap D285](../roadmap.md).

## Outcome

A file path or file location (`path:line:col`, Python and Java frames, `file:`
URIs) written in any editor can be followed:

- Holding the link modifier over it underlines it once it resolves to an
  existing file; a click opens that file at its line and column in the
  window's center, or lists the candidates when it names several.
- `editor.open-link` follows the URL or file location under the caret the
  same way: files open in Knot, URLs in the browser. Vim's `gf` runs it.
- `editor.open-link-externally` hands the URL or file under the caret to the
  system: URLs to the browser, files to their default application. Vim's `gx`
  runs it.

## Design

- Detection and resolution reuse `knot-model`'s
  [file_links](../../crates/knot-model/src/file_links.rs), as the terminal
  does ([terminal reference](../architecture/terminal.md)).
- Editors also accept a bare relative path without a line number
  (`docs/roadmap.md`); the terminal keeps requiring one. False positives drop
  out because nothing becomes a link before it resolves to an existing file.
- Resolution order: the document's folder (where the terminal uses its current
  directory), then the window's workspace folders, then the file index for
  Java class suffixes. A document with no local file (untitled, other
  providers) skips the first step.
- Hover resolves only the candidate under the pointer, in the background; the
  result is kept for the line and buffer revision it was computed for, and is
  dropped when either changes. URLs keep their synchronous path.
- Opening one or several locations is shared window code with the terminal
  (today's [terminal_files.rs](../../src/app/product/terminal_files.rs)).
- `gx` opens a file through `open_external` with its `file:` URI, which the
  platform hands to the default application.
- No default Knot keybinding for either command, as in VS Code, IntelliJ,
  Zed, Sublime, and Emacs; vim binds `gf` and `gx`.

## Exclusions

- Language-aware references (`import "./foo"` without an extension, include
  paths): that is go-to-definition territory.
- Directories: a path naming a folder is not a link.
- Terminal behavior is unchanged.

## Deferred

- A `content` menu entry for the link under the caret.

## Checkpoints

### 1. Bare paths and a document folder in `file_links` 🚧

Deliverables: `find_file_links` takes an option to accept relative paths
without a line number; `FileLinkSearch`'s `cwd` becomes a neutral base folder
that the terminal fills with its current directory and editors with the
document's folder.

Validation: unit tests for bare relative paths (accepted with the option,
refused without; times, ratios, and version numbers still refused), and for
resolution against a base folder.

Review gate: `just check`; read the API change.

**Implementation context:** [file_links.rs](../../crates/knot-model/src/file_links.rs)
(`find_file_links`, the `path:line[:column]` matcher, `FileLinkSearch`,
`resolve_file_link`) and its tests; callers in
[terminal/links.rs](../../src/app/terminal/links.rs) (`FileSearch::resolve`,
`detect`).

**Model:** Sonnet.

### 2. Shared opening of file locations

Deliverables: the window code that builds a search and opens one location or
a dropdown of several is no longer terminal-specific: it takes the window, the
base folder, and an anchor, and the terminal calls it. No behavior change.

Validation: existing terminal file-link product tests pass unchanged.

Review gate: `just check`; Cmd-click a `path:line` printed in a terminal
(for example `cargo check` output) still opens it.

**Implementation context:** rename/move
[terminal_files.rs](../../src/app/product/terminal_files.rs) to a
window-level module (e.g. `src/app/product/file_locations.rs`);
`holding_terminal` stays terminal-specific and resolves the window before
calling the shared helpers; callers in
[terminal/view.rs](../../src/app/terminal/view.rs); `FileSearch` and
`FileLocation` move out of `terminal/links.rs` if they are no longer
terminal-specific.

**Model:** Sonnet.

### 3. Modifier hover and click on file locations in editors

Deliverables: with the link modifier held, the editor finds the file
candidate under the pointer, resolves it in the background against the
document's folder and the workspace, and underlines it once found; a click
opens it through checkpoint 2's helper, anchored under the clicked text. URLs
keep precedence when both match. Results are dropped when the line, the
buffer revision, or the hovered candidate changes.

Validation: editor tests for hover over a resolvable path, a missing path,
a stale result after an edit, and the click opening the file at its position
(opener replaced as for URLs); a product test for the multi-match dropdown
and for an untitled document resolving through the workspace only.

Review gate: `just check`; in a note, Cmd-hover and click `docs/roadmap.md`,
`src/main.rs:10:5`, and a missing path; edit the line while hovering.

**Implementation context:** [editor/input.rs](../../src/app/editor/input.rs)
(`link_at`, `update_link_hover`, the modifier-click in mouse down),
`LinkHover` and `open_link` in [editor/view.rs](../../src/app/editor/view.rs),
the underline in [editor/paint.rs](../../src/app/editor/paint.rs); the
document's URI comes from the view's document; mirror the terminal's
generation check in [terminal/view.rs](../../src/app/terminal/view.rs). Tests
next to the URL ones in [editor/tests.rs](../../src/app/editor/tests.rs) and
in `src/app/product/tests/`.

**Model:** Opus — background resolution with revalidation against the
buffer revision and hover state.

### 4. Caret commands

Deliverables: `editor.open-link` and `editor.open-link-externally` act on the
URL or file location under the caret (resolution as in checkpoint 3;
several matches list under the caret). Externally, a file opens through
`open_external` with its `file:` URI. Neither has a default binding. The
[editor reference](../architecture/editor-and-languages.md) describes
editor file links and both commands.

Validation: product tests for each command on a URL, a file location, a
multi-match, and nothing under the caret (no effect); the external opener is
replaced as `workbench.openExternal`'s tests do.

Review gate: `just check`; run both commands from the palette on a URL and a
path in a note.

**Implementation context:** command ids in
[knot-model editor/commands.rs](../../crates/knot-model/src/editor/commands.rs),
declarations in
[editor/native_commands.rs](../../src/app/editor/native_commands.rs);
`open_external` in [link_open.rs](../../src/app/link_open.rs); caret-to-anchor
geometry as the completion popover uses it.

**Model:** Sonnet.

### 5. Vim `gf` and `gx`

Deliverables: in normal mode, `gf` invokes `editor.open-link` and `gx`
invokes `editor.open-link-externally`.

Validation: vim package tests that the keys parse to the new actions and
invoke the commands.

Review gate: `just check`; with the vim preset, `gf` on a path and `gx` on a
URL in a note.

**Implementation context:** the `g` prefix in
[keys.ts](../../extensions/@knot/vim/src/keys.ts), the action dispatch in
[normal.ts](../../extensions/@knot/vim/src/normal.ts) calling
`commands.invoke` as [folds.ts](../../extensions/@knot/vim/src/folds.ts)
does; tests under `extensions/@knot/vim/test` and
[crates/knot-ext-vim/tests/vim](../../crates/knot-ext-vim/tests/vim).

**Model:** Sonnet.
