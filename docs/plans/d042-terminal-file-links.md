# D042: Terminal links to files

Status: 🚧 approved, not started. Roadmap item [D042](../roadmap.md).
Terminal links today: [workbench and lifecycle](../architecture/workbench-and-lifecycle.md)
(link lookup), [terminal/links.rs](../../src/app/terminal/links.rs),
[knot-model links](../../crates/knot-model/src/links.rs).

## Outcome

With the link modifier held (Command on macOS, Control elsewhere), file
locations printed in a terminal that name an existing file are underlined, and
clicking one opens the file at its line and column in the center area of the
terminal's window. Covered output:

- cargo/rustc: `--> src/main.rs:3:5`
- Node.js: `at fn (/abs/x.js:10:5)` and `file:///abs/x.mjs:10:5`
- Python: `File "/abs/x.py", line 12, in f`
- Java: `at com.acme.Foo.bar(Foo.java:42)`
- OSC 8 `file://` hyperlinks (`ls --hyperlink`, `rg --hyperlink-format`).

When a location matches several files, an anchored popup lists them.

## Design

- **Native detection.** File-location recognition is pure `knot-model` code
  beside HTTP detection, run on every paint as today. A detected location is a
  candidate: a path (absolute, relative, or `file:` URI) or, for Java, a
  qualified-class suffix (`com/acme/Foo.java`), with an optional line and
  column. Shape rules keep plain text out: a path needs a slash or a file
  extension, so `10:30:15` or `1:2` never match. Python and Java have their
  own rules; cargo and Node share the generic `path:line[:col]` rule.
- **Resolution while the modifier is held.** Text detection costs nothing
  extra, but existence checks are I/O. Pressing the link modifier starts one
  background job resolving the viewport's candidates; output changes while
  held restart it, and the frame generation drops stale results. Only resolved
  candidates are underlined and armed; an unresolved one is plain text.
- **Resolution order.** Absolute paths and `file:` URIs as is. Relative paths
  against the terminal's current directory, then each workspace folder of the
  window (cargo prints workspace-root-relative paths); a current-directory hit
  wins alone. Java suffixes through the workspace file index. Several remaining
  matches make the link ambiguous.
- **Opening.** A native open-at-position operation opens the document in the
  terminal window's center and places the caret at line and column, revealed
  centered, and focuses the editor. An ambiguous link opens the popup-list
  anchored at the clicked cell; choosing an entry opens it.
- **Explicit links.** OSC 8 `file://` destinations with an empty or local host
  become file candidates instead of suppressing detection; other schemes still
  suppress it.

## Exclusions

- File paths in editors: [D285](../roadmap.md).
- Directories as link targets, non-file URI schemes, and package-contributed
  link providers.

## Deferred decisions

- Whether a package link-provider API is needed: only once a language's output
  needs a rule native detection cannot express.

## Checkpoints

### 1. File-location detection ✅

Done: [file_links.rs](../../crates/knot-model/src/file_links.rs). A relative
path matches only with a line number; absolute paths and `file:` URIs need none.

Deliverable: `knot-model` finds file-location candidates in a line of text,
with byte ranges like `TextLink`.

Validation: unit tests with one realistic sample per case (cargo error, Node
test failure with both path and `file:` URL frames, Python traceback, Java
stack trace), trailing punctuation and parens, Windows drive paths only if
free, and negatives (times, ratios, version numbers, URLs).

Review gate: read the tests' samples; `just check`.

**Implementation context:** add `crates/knot-model/src/file_links.rs` (export
from `lib.rs`) mirroring `links.rs`'s `find_links(text, clipped)`; a
`FileLink { range, target: FileTarget::{Path, ClassSuffix}, line, column }`.
Reuse the clipped-at-end rule.

**Model:** Sonnet.

### 2. Candidate resolution ✅

Done: `resolve_file_link` in [file_links.rs](../../crates/knot-model/src/file_links.rs)
and `FileIndex::find_suffix`.

Deliverable: an async model function resolving a candidate to zero, one, or
several file URIs from the current directory, the workspace folders, and the
file index.

Validation: unit tests over a temp directory: current directory wins,
workspace-root fallback, absolute and `file:` paths, missing file, directory
rejected, Java suffix with one and two matches.

Review gate: `just check`.

**Implementation context:** new function in `file_links.rs` taking plain data
(the candidate, `Option<PathBuf>` cwd, workspace root URIs) and the
`FileSystemProvider`/`FileIndex` (`crates/knot-model/src/files/index.rs`); add
a suffix query to `FileIndex` next to `search`. Stats run off the foreground.

**Model:** Sonnet.

### 3. Open a document at a position ✅

Done: `open_document_at` in `src/app/product/operations.rs` and
`EditorState::set_caret_at_line_column`.

Deliverable: a native operation that opens a file URI in a window's center
and places the caret at a 1-based line and optional column, revealed centered,
clamped to the text.

Validation: product test opening a file at a line and column, and past the end.

Review gate: `just check`.

**Implementation context:** extend `open_document` / `OpenOptions` in
`src/app/product/operations.rs` with an optional position applied in the
completion once the editor exists; mirror what the bookmarks package does
(`setSelection` with `reveal: "center"`) natively. Tests under
`src/app/product/tests/files.rs`.

**Model:** Sonnet.

### 4. Terminal file candidates in the link grid ✅

Done: `FileCandidate` in [terminal/links.rs](../../src/app/terminal/links.rs).

Deliverable: `LinkGrid` records file candidates (detected and OSC 8 `file://`)
with their cells, not yet actionable.

Validation: `terminal/links.rs` tests: a cargo error across a soft wrap, an
OSC 8 `file://` link, a non-local `file://` host still suppressing detection,
HTTP behavior unchanged.

Review gate: `just check`.

**Implementation context:** `src/app/terminal/links.rs` `find_links` /
`detect`; keep `LinkTarget` for actionable links and add a candidate list.

**Model:** Sonnet.

### 5. Resolve while the modifier is held, and open 🚧

Deliverable: modifier press resolves the viewport's candidates in the
background; resolved ones underline and arm like HTTP links; a click opens a
single match at its position in the terminal window's center.

Scope: a location matching several files stays plain text until checkpoint 6.
Modifier changes reach only the focused terminal, so pointer motion with the
modifier held starts resolution over an unfocused one.

Validation: `mouse_tests.rs`: modifier press then click opens the resolved
file with position; a stale resolution (output changed, generation bumped,
modifier released) is ignored; an unresolved candidate is plain text.

Review gate: run `cargo build` on a crate with an error, a failing Node test,
a Python traceback, and a Java stack trace in a terminal (Try: commands
written to `post-init.js`); Cmd-click each location. `just check`.

**Implementation context:** `src/app/terminal/view.rs`
`on_modifiers_changed`, `hover_link`, `activate_link`, and the `open_link`
`LinkOpener` seam (`src/app/link_open.rs`) for a file opener tests replace;
current directory from `TerminalSession::current_directory`
(`session.rs`); workspace folders from the window. Revalidate on the
session generation as `ArmedLink` does.

**Model:** Opus — asynchronous results racing output, lifecycle, and
modifier state.

### 6. Ambiguity popup

Deliverable: clicking an ambiguous link opens the popup list anchored at the
clicked cell, listing workspace-relative paths; choosing one opens it at the
position; Escape dismisses.

Validation: terminal view test opening the popup and choosing an entry.

Review gate: Cmd-click a Java frame whose class name exists in two modules;
`just check`. Then move what lasts into the architecture and decisions docs
and delete this plan.

**Implementation context:** `crates/knot-model/src/popup_list.rs` and its
painting in `src/app/view_controls.rs` (as breadcrumbs use it).

**Model:** Sonnet.
