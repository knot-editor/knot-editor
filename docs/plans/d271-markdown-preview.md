# D271 — Markdown preview

Status: 🚧 approved, not started. Source: [roadmap D271](../roadmap.md).

## Outcome

`Markdown: Open Preview` and `Markdown: Open Preview to the Side` open a
rendered preview of the focused Markdown document in a center tab of its own.
The preview follows the buffer as it is edited, follows the theme, renders
Mermaid diagrams, sanitized raw HTML, local and remote images, and opens links
in Knot or the system browser. Scrolling the source editor scrolls the
preview, and scrolling the preview scrolls the editor.

## Design

- **Surface.** A composite of `@knot/language-markdown` whose layout is a
  column holding one `web` member. A web view already counts as a view of a
  layout; only the `knot.d.ts` wording (“at least one editor or tree”) is
  stale. A document has at most one preview: opening it again reveals the
  existing tab, and closing the document closes its preview. Previews are not
  restored after a restart, since composites are not recorded in layouts.
- **Rendering in the page.** The package sends `{ text, documentUri }` to the
  page on each buffer change; the page renders with markdown-it (with source
  line maps as `data-line`), sanitizes with DOMPurify (no scripts or event
  handlers, as VS Code does), and loads Mermaid only when a diagram is
  present. The libraries are vendored under the package's `assets/`.
- **Images and links.** Relative image sources resolve against the document's
  folder and load through `/resource/`, with the document folder and the
  workspace roots as `roots`. Remote images load with `remote: true` under the
  `network` entitlement. A relative link opens the file in Knot, `#anchor`
  scrolls the page, and `http(s):` and `mailto:` open in the system browser.
- **Scroll sync.** The preview follows the last-focused editor on its
  document, found through window focus observation and
  `workbench.editor(target)`. Editor → page maps the top visible line to the
  nearest `data-line` element; page → editor posts the top source line and
  calls `scrollTo`. Each side ignores the echo of its own scroll.

### API additions

- `Editor.onDidChangeViewport(listener)` and `Editor.scrollTo(row)`.
- `workbench.openExternal(url)` over the existing `link_open` browser opener;
  D042 reuses it.
- Theme in every web page: native code injects the active theme's color keys as
  CSS variables (`--knot-<color-key>`, with `.` as `-`) and `color-scheme`, and
  updates them when the theme changes.
- `beside: true` on `OpenCompositeOptions`: opens the tab in the pane right of
  the target's pane, splitting it when there is none.
- A `language:<id>` command condition term, so the preview commands exist
  only on Markdown editors ✅.

## Exclusions

- Restoring previews across restarts.
- A preview that follows whichever Markdown editor is active (VS Code's
  unlocked preview).
- Export to HTML or PDF, print, and math rendering.
- Gating remote images on workspace trust (noted under D124).

## Deferred decisions

None.

## Checkpoints

### 1. Editor viewport event and `scrollTo` ✅

Done: `Editor.onDidChangeViewport` and `Editor.scrollTo`
([commands and keys](../extension-api/commands-and-keys.md)); the fake host
in `scripts/extensions/testing/host.ts` supports both, with `scrollEditor` for
user scrolls. The event follows layouts only, so an edit above the top row
that keeps the first row's number reports nothing.

### 2. `workbench.openExternal` ✅

Done: `workbench.openExternal(url)` for `http:`, `https:`, and `mailto:`
(others are a TypeError), through a replaceable `ExternalOpener` global in
`src/app/link_open.rs`.

### 3. Theme variables in web pages ✅

Done: every web page gets the active theme as `--knot-<color-key>` variables
and `color-scheme`, kept current across theme changes
([extension web views](../architecture/extension-host.md#extension-web-views)).

### 4. Open a composite beside ✅

Done: `beside: true` on `OpenCompositeOptions` opens the tab in the pane right
of the destination's pane, splitting it when there is none, and overrides
`preview` ([composites](../extension-api/ui.md)).

### 5. Preview tab with live rendering ✅

Done: `Markdown: Open Preview` and `Markdown: Open Preview to the Side` in
`@knot/language-markdown` (`src/preview.ts`, page in `assets/`), one preview
per document, closed with it. markdown-it, DOMPurify, and Mermaid are vendored
under `assets/vendor` by `scripts/update-markdown-preview-assets.sh`, which pins
their versions. The package test runner has no DOM, so rendering and
sanitizing were checked in the app only; package tests cover the registry and
the message shape.

### 6. Commands on the active editor while focus is elsewhere ✅

Done: `CommandTarget.activeEditor` is the center's active editor, and a
`language:<id>` term falls back to it while focus is on no editor, for
dispatch, keys, and `commands.list` alike
([commands](../architecture/commands.md)); the preview commands use it.

### 7. Images and links ✅

Done: the page resolves image and link URLs against the document's URI
(`assets/links.js`); local images load through `/resource/` with the document
folder and workspace roots (fixed at creation) as `roots`, remote images under
the package's `network` entitlement. Relative links open in the editor, anchors
scroll to GitHub-style heading ids, and `http(s):` and `mailto:` open outside
Knot. The page script was checked in the app only; package tests cover the URL
logic.

### 8. Scroll sync ✅

Done: the page and the last focused editor on the document follow each
other's scrolling through the blocks' `data-line` (`assets/scroll.js`), each
side ignoring the scroll it caused. The fake host records page posts and posts
from the page. Whole rows make the sync step visibly; checkpoint 9 makes it
continuous.

### 9. Fractional editor scroll 🚧

Deliverables: `Viewport` gains a fractional `top` row, `onDidChangeViewport`
fires on any change of it (coalesced per frame), and `scrollTo` accepts a
fractional row; the preview sync sends fractional lines both ways.
Validation: product tests for the fractional viewport and `scrollTo`; package
tests for the fractional sync; the fake host supports both.
Review gate: `just check`; scroll each side of a long README side by side with
a trackpad: the other side moves continuously, without row steps.

**Implementation context:** viewport reporting and `scrollTo` in
`src/app/editor.rs` and `src/app/extensions/host/handlers.rs`, tests in
`src/app/product/tests/editor_api.rs`; `Viewport` in
`crates/knot-host/src/js/knot.d.ts`; `scrolledLine` and `fromPage` in
`src/preview.ts`, which floor the line today.

**Model:** Opus — native scroll precision and the sync's echo suppression.

### 10. Show source from the preview

Deliverables: `Markdown: Show Source`, available only while a preview tab
has focus, reveals the document's editor, or opens the document again when its
editor tab was closed.
Validation: package tests for both cases with the fake host.
Review gate: `just check`; close a README's editor tab and run the command
from its preview.

**Implementation context:** `src/preview.ts` (the `previews` registry);
`documents.open`.

**Model:** Sonnet.
