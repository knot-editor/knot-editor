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

### 1. Bare paths and a document folder in `file_links` ✅

Done: `find_file_links(text, clipped, bare_paths)` accepts relative paths
without a line number when `bare_paths` is set (a letter is required);
`FileLinkSearch.cwd` is now `base`, which the terminal fills with its current
directory. See [file_links.rs](../../crates/knot-model/src/file_links.rs).

### 2. Shared opening of file locations ✅

Done: [file_locations.rs](../../src/app/product/file_locations.rs) builds the
search and opens one location or a dropdown of several for any window; the
terminal calls it through [terminal_files.rs](../../src/app/product/terminal_files.rs).
`FileLocation` and `FileSearch` still live in `terminal/links.rs`.

### 3. Modifier hover and click on file locations in editors ✅

Done: the editor resolves the location under the pointer through
`KnotWindow::editor_file_search` and opens it with `open_editor_files` (see
[file_locations.rs](../../src/app/product/file_locations.rs)); hover state is
`FileHover` in [editor/view.rs](../../src/app/editor/view.rs), and any buffer
edit drops it. The pointer shows a hand over a hovered link. Cross-file
Back/Forward was found missing and is now [D286](../roadmap.md).

### 4. Caret commands 🚧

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
