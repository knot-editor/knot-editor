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

## Exclusions

- Restoring previews across restarts.
- A preview that follows whichever Markdown editor is active (VS Code's
  unlocked preview).
- Export to HTML or PDF, print, and math rendering.
- Gating remote images on workspace trust (noted under D124).

## Deferred decisions

None.

## Checkpoints

### 1. Editor viewport event and `scrollTo` 🚧

Deliverables: `Editor.onDidChangeViewport(listener)` reports `Viewport` after
the view's layout changes the first row or row count; `Editor.scrollTo(row)`
puts `row` at the top, within the text, without moving the caret.
Validation: model tests for clamping; host tests for the event after
`scrollBy`, resize, and folds, for `scrollTo`, and for disposal and teardown.
Review gate: `just check`; a `post-init.js` Try: command that logs viewport
changes of the focused editor and scrolls it to row 100.

**Implementation context:** viewport state is in
`crates/knot-model/src/editor.rs` (`scroll_top`, `viewport_rows`); `scrollBy`
and `viewport` handlers in `src/app/extensions/host/handlers.rs` are the
pattern for `scrollTo`. Mirror an existing editor-scoped listener
(`Buffer.onDidChange` in `crates/knot-host/src/js/bootstrap.ts`) for
admission and disposal. Declare both in `crates/knot-host/src/js/knot.d.ts`.

**Model:** Opus — a new event with lifecycle and coalescing invariants.

### 2. `workbench.openExternal`

Deliverables: `workbench.openExternal(url)` for `http:`, `https:`, and
`mailto:` (others are a TypeError), through a replaceable `LinkOpener` so
tests substitute it.
Validation: host tests with a test opener.
Review gate: `just check`; a Try: command opening a URL.

**Implementation context:** `src/app/link_open.rs` (`browser_opener`);
handlers in `src/app/extensions/host/handlers.rs`; declaration in
`crates/knot-host/src/js/knot.d.ts`.

**Model:** Sonnet.

### 3. Theme variables in web pages

Deliverables: every web page gets the theme as CSS variables and
`color-scheme` on load and on theme change.
Validation: model tests for the variable stylesheet in `knot_model::web`; an
app test that a theme change reaches a live page's message queue.
Review gate: `just check`; a Try: command opening a web composite that paints
with `var(--knot-editor-background)`, checked across a theme switch.

**Implementation context:** `src/app/web_view.rs` and
`crates/knot-model/src/web.rs` for page serving and messages; theme global in
`src/app/theme.rs`. Variables reach the page through the bridge script, not
the page's HTML, so `setHtml` keeps them.

**Model:** Sonnet.

### 4. Open a composite beside

Deliverables: `beside: true` on `OpenCompositeOptions`; the stale “editor or
tree” wording fixed.
Validation: product tests in `src/app/product/tests/composite.rs` for an
existing right pane, a new split, and a web-only layout.
Review gate: `just check`; a Try: command opening a web-only composite beside.

**Implementation context:** `src/app/extensions/host/composites.rs` (open,
destination resolution); pane split logic behind `split.right` in
`src/app/product/commands.rs` (`split`).

**Model:** Sonnet.

### 5. Preview tab with live rendering

Deliverables: vendored markdown-it, DOMPurify, and Mermaid in
`extensions/@knot/language-markdown/assets/` with a script that updates them;
the page script; the two commands on Markdown editors; one preview per
document, revealed again, closed with its document; live updates; theme
styling.
Validation: package tests for the preview registry (reveal, close with the
document); a page test of rendering and sanitizing in the package test runner
if it has a DOM, otherwise model-level tests of the message shape only.
Review gate: `just check`; open a README with tables, code, raw HTML with a
`<script>`, and a Mermaid block; edit it and switch themes.

**Implementation context:** `extensions/@knot/language-markdown/src/extension.ts`
(registration), `knot.jsonc` (commands); asset serving in
`crates/knot-bundled/src/build.rs` (`collect_assets`); composite usage in
`extensions/@knot/diff/src/extension.ts`; licenses in the manifest.

**Model:** Sonnet.

### 6. Images and links

Deliverables: relative and absolute local images through `/resource/` with the
document folder and workspace roots as `roots`; remote images with the
`network` entitlement; link handling as in the design.
Validation: package tests for URL classification and resolution against the
document URI.
Review gate: `just check`; a README with a local image, a badge, a relative
`.md` link, an anchor, and a web link.

**Implementation context:** `onLink` and `roots` in `web.create`
(`docs/architecture/extension-host.md#extension-web-views`); `workbench.open`
for files; `openExternal` from checkpoint 2.

**Model:** Sonnet.

### 7. Scroll sync

Deliverables: bidirectional sync as in the design, following the last-focused
editor on the document, with echo suppression.
Validation: package tests for line ↔ element mapping and echo suppression
with a fake editor and page.
Review gate: `just check`; scroll each side of a long README side by side,
then edit near the top and scroll again.

**Implementation context:** focus observation as in
`extensions/@knot/bookmarks/src/extension.ts` (`focusedView`);
`workbench.editor(target)`; checkpoint 1's API.

**Model:** Opus — two-way sync with echo suppression across async boundaries.
