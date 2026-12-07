# D021 — Web view surface for packages

Status: 🚧 approved, not started. Source: [roadmap D021](../roadmap.md).
Unblocks D271 (Markdown preview).

## Outcome

A package shows HTML in a layout member of a composite view or a layout tool
window. The web view knows nothing of its content. It has an asynchronous
message channel with its package, a sandbox, and access to the package's assets
and to resource URIs under roots the package grants. Keys reach Knot's keymap
first, and gpui overlays stay visible over it. It works on macOS, Windows, and
Linux X11. On Wayland the member shows an error until D273 lands.

## Design

### Engine: wry child views

A wry `WebView` is created with `build_as_child` on the gpui window's raw
handle (gpui's `Window` implements `HasWindowHandle`). The system engine is
used: WKWebView, WebView2, and WebKitGTK on X11. Chromium (CEF) was rejected
because of its size. Offscreen WebKit for Linux (WPE, or WebKitGTK in a helper
process) is the Wayland answer, but it is a second backend, so it is deferred
to D273. gpui-component 0.5 shipped an experimental wry web view on the same
principle and later removed it. The spike checks why before Knot depends on
the approach.

- `crates/knot-webview` (new leaf crate, no gpui) owns wry: creating a child
  view on a raw window handle, bounds, visibility, focus, scripts, the IPC
  handler, the custom scheme, navigation and new-window handlers, snapshots,
  and the X11 GTK pump. It mirrors `knot-terminal`'s position in the crate map.
- Pure policy goes in `knot-model::web`: CSP construction, `knot://` URL
  mapping, root checks, and link classification, all with plain tests.
- The application owns the `WebView` gpui entity, the composite leaf, and the
  host operations.
- Without a native window (tests), or on Wayland, the entity keeps its model
  state (HTML, queued messages) and paints a placeholder or the error.

### Overlays

A native view paints above gpui. While any gpui overlay intersects the web
view's bounds (picker, transient input, popovers including completion, context
menus, notices, tab drag), the live view is hidden. Its last snapshot is
painted in its place.

### Keys and focus

Knot-side focus on a web leaf makes the native view first responder. Focus
leaving the leaf gives native focus back to the gpui view. While the web view
holds native focus, a native key monitor passes each key-down through the
window's `KeyRouting`. A key the keymap claims never reaches the page; any
other key goes to the page. A click in the page focuses its leaf.

### API

- `knot.web.create({ html, roots?, remote? })` returns an `ExtensionWebView`
  handle with `setHtml`, `post(message)`, `onMessage`, `onLink`, and disposal.
- A layout places it with a `{ type: "web", view }` member, in composites and
  layout tool windows alike.
- A handle shows in at most one place. A keyed member keeps its live page
  across layout replacement, as editors keep theirs.
- The lifecycle that created a handle owns it.

### Sandbox and loading

- Pages are served over `knot://`. The page HTML comes with a CSP header that
  the page's own `<meta>` can only tighten. By default a page can load
  `knot:` URLs, `data:` URLs, `blob:` URLs, and inline script and style.
- The package's `assets/` folder is served under its own origin. Installed
  packages read it from disk; for bundled packages, the `knot-bundled` build
  script embeds it.
- Resource URIs under the granted `roots` are read through resource providers.
- Leaving the page is blocked, and a link click becomes an `onLink` event.
  New windows are blocked.
- `remote: true` adds `https:` to the CSP and requires a new `network`
  entitlement, which D222 reuses for `fetch`. Without the entitlement, `create`
  rejects with `EntitlementNotDeclared`.

## Exclusions

- Wayland rendering (D273).
- Devtools, printing, find in page, and zoom inside the page beyond following
  the application zoom.
- Web views as center tabs other than composite members, and web views in
  popovers or editor zones.
- Any Markdown-specific behavior (D271).

## Deferred decisions

- Whether page zoom follows the application zoom or the composite's fixed
  scale. Decide in checkpoint 3 from what the spike shows.
- Snapshot latency: if snapshots are too slow for overlays that open on
  typing (completion), fall back to hiding the view with a placeholder. The
  spike measures this.

## Checkpoints

### 1. macOS spike

Prove the approach on a throwaway branch: a hardcoded wry child view painted
inside a composite member. Record the findings in this plan, update the later
checkpoints, and discard the code.

- Bounds follow window resize, splits, divider drags, and zoom; scale factor
  and the Islands corner radius behave correctly.
- Tab switches, hidden tool windows, minimized windows, and closed panes hide
  the view.
- `takeSnapshot` latency, and whether a snapshot can be painted fast enough
  for completion.
- A local key monitor can route keys through `KeyRouting` and decide each one
  before WKWebView sees it.
- Why gpui-component dropped its web view (its git history or issues).

**Implementation context:** gpui-component 0.5.1's `src/webview.rs` (in the
cargo registry) is the reference element: bounds set in prepaint, plus a
hitbox. Mount it as a temporary `Leaf` variant in `src/app/view_layout.rs`,
opened from a temporary developer command. Key interception lives in
`src/app/product/key_routing.rs`.

**Validation:** manual only; findings written here.
**Review gate:** the user reads the findings and approves the remaining
checkpoints or a change of approach.
**Model:** Opus — this checkpoint decides whether the approach holds.

### 2. Web view handle and layout member, headless

The API and layout plumbing, with a placeholder painted instead of a page.

- `knot.web.create`, `setHtml`, `post`, `onMessage`, `onLink`, and disposal,
  with the lifecycle owning handles and cleaning them up at teardown.
- A `web` member in composites and layout tool windows; a `Leaf::Web`, with
  focus and command targets naming it.
- The one-placement rule, and keyed survival across layout replacement.
- Typings in `knot.d.ts`.

**Implementation context:** mirror `buffers.create` and `ExtensionBuffer`
handles for identity and ownership. Add a `ContentWire::Web` member in
`src/app/extensions/host/composites.rs` and `ContentSpec::Web` / `Leaf::Web` in
`src/app/view_layout.rs`, keyed reuse as for editors. The new entity goes in
`src/app/web_view.rs`. Lifecycle cleanup goes where buffer and embedded-view
registrations are released. The view-tree kind `web` goes in
`src/app/view_tree.rs` and the `kind` unions of `knot.d.ts`.

**Validation:** host tests for create, post, dispose, teardown, the placement
refusal, and keyed survival; layout tests for the member.
**Review gate:** a Try: command in `post-init.js` opens a composite with a
web member next to an editor; the placeholder shows, focus moves between
the members, and closing the composite disposes the handle.
**Model:** Opus — handle lifecycle and layout reuse invariants.

### 3. Native view on macOS

`knot-webview` with wry, attached to the entity on macOS.

- Child view creation on the window handle; bounds from prepaint;
  visibility for tab switches, hidden panes, minimized windows, and layout
  removal; disposal.
- HTML loaded with wry's `load_html`. `post` goes out through
  `evaluate_script`, and the page's `knot.post` comes back through the IPC
  handler into `onMessage`.

**Implementation context:** add the new crate to the workspace and to the
crate map in `docs/architecture.md`. The entity in `src/app/web_view.rs`
creates the native view on first paint with a window and keeps model state
otherwise. Revalidate the lifecycle and the handle before delivering IPC
messages on the foreground.

**Validation:** unit tests for the message bridge script and the model
state; `just check`.
**Review gate:** the checkpoint 2 Try: command shows a real page that echoes
messages; splitting, switching tabs, and hiding the tool window behave
correctly.
**Model:** Opus — native view lifecycle under gpui's frame model.

### 4. Linux X11 and the Wayland error

- GTK initialized and pumped beside gpui's event loop; child views on X11, with
  bounds, visibility, and messages as on macOS; the Wayland error painted in the member.
- `libwebkit2gtk-4.1-dev` added to the CI and development setup.

**Implementation context:** `knot-webview`'s Linux module, where the GTK pump
is driven from a gpui foreground timer or the GLib file descriptors;
`.github/workflows/ci.yml`; `docs/development.md`.

**Validation:** `just check` on Linux CI; a unit test for backend selection
on Wayland.
**Review gate:** smoke-check the Try: composite under X11 and confirm the
error under Wayland.
**Model:** Opus — integrating a second event loop.

### 5. Windows smoke check

- WebView2 child view with bounds, visibility, and messages as on macOS.

**Implementation context:** `knot-webview`'s Windows module; wry's
`WebViewExtWindows`.

**Validation:** Windows CI build.
**Review gate:** smoke-check the Try: composite on Windows.
**Model:** Sonnet.

### 6. Focus and key routing

- Knot focus moves native first responder to and from the web view; a click
  in the page focuses its leaf.
- A native key monitor sends keys through `KeyRouting`, and keys the keymap
  claims never reach the page. Keys of a sequence that stops matching are
  re-delivered to the page.

**Implementation context:** `src/app/product/key_routing.rs` (the
interceptor and `KeyRouter`); `knot-webview` exposes focus and a per-platform
key hook: an `NSEvent` local monitor through wry's `WebViewExtMacOS`,
WebView2's accelerator-key event through `WebViewExtWindows`, and a
`key-press-event` handler on the WebKitGTK widget on X11.

**Validation:** routing tests at the `KeyRouting` boundary with a web leaf
focused (claimed keys, unclaimed keys, a broken sequence).
**Review gate:** in the Try: composite, the palette key opens the palette from
inside the page, typing in a page `<input>` works, and arrow keys scroll the
page, on macOS and smoke-checked on Windows and X11.
**Model:** Opus — key routing invariants.

### 7. Overlays over the web view

- Track gpui overlay rectangles per window. While one intersects a web view,
  hide the live view and paint its snapshot; restore it when the overlay
  closes.

**Implementation context:** the overlay sources are `src/app/picker.rs`,
`src/app/transient.rs`, `src/app/completion.rs`, `src/app/context_menu.rs`,
`src/app/notifications.rs`, `src/app/product/tab_drag.rs`, and popovers. The
snapshot API lives in `knot-webview`: WKWebView `takeSnapshot`, WebView2
`CapturePreview`, and WebKitGTK `get_snapshot`.

**Validation:** tests that each overlay kind reports its rectangle and that
intersection switches the leaf to its snapshot.
**Review gate:** open the palette, a context menu, and a notice over the
page; drag a tab across it,
on macOS and smoke-checked on Windows and X11.
**Model:** Sonnet.

### 8. `knot://` scheme and sandbox

- Page HTML served over `knot://` with the CSP header; `setHtml` reloads
  through the scheme.
- Navigation away from the page is blocked and link clicks become `onLink`
  events; new windows are blocked.

**Implementation context:** CSP construction and URL mapping go in
`knot-model::web`; the custom protocol and navigation handlers are wired in
`knot-webview`.

**Validation:** model tests for the CSP and URL mapping; host tests for
`onLink`.
**Review gate:** the Try: page has a remote image (blocked), a link (reaches
`onLink`), and a `window.open` (blocked).
**Model:** Sonnet.

### 9. Package assets

- A package's `assets/` folder served under its origin: from disk for
  installed packages, embedded for bundled ones.

**Implementation context:** `crates/knot-bundled` (`BundledSource` gains
assets, and its build helper embeds `assets/`); installed package discovery
under `src/app/extensions`; serving in the scheme handler from checkpoint 8.

**Validation:** build-helper and discovery tests; scheme tests for serving an
asset and rejecting paths outside the folder.
**Review gate:** the Try: page loads a script and an image from the personal
config's or a test package's `assets/`.
**Model:** Sonnet.

### 10. Resource roots

- `roots` in `create`; `knot://` URLs under a root read through resource
  providers; anything outside the roots is refused.

**Implementation context:** root checks go in `knot-model::web`; reads go
through the existing resource providers (see
[documents and persistence](../architecture/documents-and-persistence.md)).

**Validation:** model tests for root containment; scheme tests for reads.
**Review gate:** the Try: page shows an image from the workspace folder.
**Model:** Sonnet.

### 11. `network` entitlement and remote content

- `Entitlement::Network` with its consent summary; `remote: true` widens the
  CSP and requires the entitlement.

**Implementation context:** `crates/knot-model/src/extensions/package.rs`
(`Entitlement`), the consent and management surfaces that list entitlements,
and the CSP builder from checkpoint 8. Update D222 in the roadmap to say the
entitlement exists.

**Validation:** entitlement parsing and consent tests; host test for the
`EntitlementNotDeclared` rejection; CSP test.
**Review gate:** the Try: page with `remote: true` shows a remote image once
granted.
**Model:** Sonnet.

### 12. Documentation

- Move the lasting design into the architecture references (semantic UI and
  composite views, extension host for the API and entitlement) and record the
  engine choice and sandbox in `docs/decisions/platform.md` and
  `docs/decisions/extension-host.md`. Delete this plan.

**Model:** Sonnet.
