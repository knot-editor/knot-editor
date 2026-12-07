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
to D273. gpui-component's experimental wry web view did not die: it moved to
the `gpui-webview` crate (longbridge/gpui-kit, `crates/webview`, wry 0.57) and
is maintained. Version 0.13 needs gpui-pre 0.3.16 and gpui-kit 0.13. Its macOS, X11, and Windows
modules are the reference for the platform work.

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

The page follows the application zoom through wry's `zoom`.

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

- Whether to build on `gpui-webview` instead of a Knot wry layer. Decide at
  the checkpoint 3 review (the findings recommend against it).

## Checkpoints

### 1. macOS spike ✅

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

**Findings:** the approach holds. Input came from synthetic `NSEvent`s posted
through `NSApp`, which pass through the same local monitor as hardware input.
The spike code is parked on the local branch `spike/d021-web-view`.

- Placement: `build_as_child` on the gpui window works with bounds set in
  prepaint. The first view takes 80–140 ms to create and later ones about
  35 ms. Bounds follow window resize, tab moves into splits, layout tool
  windows, and application zoom.
- Visibility: an element painted last in the window root hides every web
  view that was not prepainted this frame. That covers tab switches, hidden
  tool windows, and closed tabs. Minimizing and restoring needs nothing.
- Snapshots: `takeSnapshot` returns in 9–18 ms, and TIFF encoding adds
  1–2 ms (1–2 MB on Retina). The working sequence is: when an overlay opens,
  request a snapshot while the live view still shows, then hide the view and
  paint the snapshot under the overlay once it arrives. The overlay is hidden
  for about one frame, which is fast enough for completion. A gpui notice
  over the page was hidden, so notices must count as overlays.
- Keys: a local key-down monitor calls the window's key routing
  synchronously and decides in under 2 ms. Unclaimed keys (text, arrows)
  reach the page; ⌘⇧P opened the palette and never reached it. Three gaps
  remain for checkpoint 8:
  - Keys of a broken sequence (⌘K then x) are swallowed. They must be kept
    as their original `NSEvent`s and replayed into the page.
  - The keymap claims ⌘A, ⌘C, ⌘V, and the other edit keys, so the page never
    sees them. A focused web leaf must handle those commands by sending the
    AppKit edit selectors to the page.
  - The monitor's synchronous `AsyncApp::update` panics if the app is
    already borrowed, for example in a nested run loop. When it is, the key
    must go to the page instead.
- Focus: focus-in and focus-out subscriptions on the leaf's focus handle
  move the first responder, and focus leaving the leaf gives the keyboard
  back. A click monitor forwards page clicks to gpui as a mouse-down, which
  focuses the leaf.
- Corners: rounding the layer's corners works, but only the corners that
  coincide with the card's corners should be rounded (`maskedCorners`). The
  container must paint no background behind the view, and the bounds must be
  inset by the pane's border, which the view otherwise covers.
- Not exercised: divider drags (they use the same prepaint path as resize
  and splits) and moving between displays with different scale factors.

### 2. gpui upgrade ✅

Landed on main as a general version update: gpui-pre 0.3.16, gpui-component
and gpui-kit-assets 0.13. `open_window` now opens on a later foreground turn,
so product windows open without waiting and tab tear-out awaits the native
window. Smoke-tested manually on macOS.

### 3. gpui-webview spike 🚧

Repeat the spike on `gpui-webview` to decide whether Knot builds on it. On the
spike branch, add `gpui-webview` and replace the spike's native layer with its
`WebView`. Record the findings here, update the later checkpoints, and discard
the code.

- Its element under Knot's layout: bounds, clipping, and the frame-end hiding.
- Its click monitor beside Knot's key monitor, focus in and out, and its edit
  commands against Knot's keymap.
- Snapshots and corner masking through `raw()`.

**Validation:** manual only; findings written here.
**Review gate:** the user reads the findings and decides whether to adopt
`gpui-webview`.
**Model:** Opus — this checkpoint decides the platform layer.

**Findings:** it works under Knot, but Knot has to wrap it in nearly
everything the checkpoint 1 layer did. Recommendation: do not depend on it.
Build `knot-webview` and port its Linux and Windows fixes (Apache-2.0, with
attribution). Same input harness as checkpoint 1; the spike code is the second
commit on `spike/d021-web-view`.

- Dependency: `gpui-webview` pulls `gpui-kit`, which links
  `gpui-pre-platform` (with Wayland and X11 features) into the `knot` library.
  That breaks the rule that only the binary links gpui's platform crates. It
  also needs a `&mut Window` to build, so it cannot sit in a gpui-free leaf
  crate.
- Element: its prepaint places the view at bounds that follow Knot's layout,
  splits, and layout tool windows (including maximize), and adds a
  mouse-blocking hitbox. On gpui-pre it ignores partial clips: a partly
  clipped view keeps its full bounds. No Knot member is partly clipped today.
- Hiding: it has no frame-end pass. A view that is not prepainted (tab switch,
  hidden tool window) stays on screen, so Knot's frame-end pass is still
  needed. Its prepaint skips a hidden view, so Knot must also show the view
  again from an element painted before it. Closing the tab drops the view,
  which hides it.
- Overlays: its answer is window composition in `gpui-fast`, a different gpui
  fork. On gpui-pre the view covers overlays, so checkpoint 9's snapshot
  approach stays. Snapshots through `raw()` took 16 ms.
- Focus: its click monitor forwards presses and releases and focuses its own
  handle. Rendered inside the leaf's tracked element, the leaf counts as
  focused, and its focus-out gives the keyboard back. Knot still has to give
  the page the keyboard when Knot focus moves to the leaf.
- Keys: it has no key monitor. Knot's monitor runs beside its click monitor
  and routes keys as in checkpoint 1. Its edit commands are gpui-kit actions
  that Knot's keymap never dispatches (⌘A was claimed by Knot), and its
  AppKit edit helper is private to the crate.
- Corners: masking through `raw()` works as in checkpoint 1.
- What it does offer: Linux X11 setup, GTK pumping, and X11 keyboard and
  pointer fixes, plus Windows clipping. Checkpoints 6 and 7 already point to
  those modules.

### 4. Web view handle and layout member, headless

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
`src/app/view_tree.rs` and the `kind` unions of `knot.d.ts`. `CommandView`
gains a `Web` variant. In `crates/knot-host/src/js/bootstrap.ts`,
`compositeLayout` must accept the `web` type, and `compositeLayoutJson`'s
"needs a view" check must count a web member as a view.

**Validation:** host tests for create, post, dispose, teardown, the placement
refusal, and keyed survival; layout tests for the member.
**Review gate:** a Try: command in `post-init.js` opens a composite with a
web member next to an editor; the placeholder shows, focus moves between
the members, and closing the composite disposes the handle.
**Model:** Opus — handle lifecycle and layout reuse invariants.

### 5. Native view on macOS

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
otherwise. Hide views that were not painted with an element painted last in
the window root (see the spike findings). Mask only the corners that
coincide with the card's corners, paint no background behind the view, and
inset the bounds by the pane border. Revalidate the lifecycle and the handle
before delivering IPC messages on the foreground.

**Validation:** unit tests for the message bridge script and the model
state; `just check`.
**Review gate:** the checkpoint 4 Try: command shows a real page that echoes
messages; splitting, switching tabs, and hiding the tool window behave
correctly.
**Model:** Opus — native view lifecycle under gpui's frame model.

### 6. Linux X11 and the Wayland error

- GTK initialized and pumped beside gpui's event loop; child views on X11, with
  bounds, visibility, and messages as on macOS; the Wayland error painted in the member.
- `libwebkit2gtk-4.1-dev` added to the CI and development setup.

**Implementation context:** `knot-webview`'s Linux module, where the GTK pump
is driven from a gpui foreground timer or the GLib file descriptors;
`.github/workflows/ci.yml`; `docs/development.md`. `gpui-webview`'s
`linux.rs` handles X11 problems it has hit: an X11 `BadWindow` abort when a
view is dropped, the keyboard following the pointer instead of the click,
and hover and clicks stopping after a view is removed.

**Validation:** `just check` on Linux CI; a unit test for backend selection
on Wayland.
**Review gate:** smoke-check the Try: composite under X11 and confirm the
error under Wayland.
**Model:** Opus — integrating a second event loop.

### 7. Windows smoke check

- WebView2 child view with bounds, visibility, and messages as on macOS.

**Implementation context:** `knot-webview`'s Windows module; wry's
`WebViewExtWindows`. Building a WebView2 view pumps messages, which runs gpui
tasks while the app is borrowed (`gpui-webview` issue 3984), so build it
outside an app update.

**Validation:** Windows CI build.
**Review gate:** smoke-check the Try: composite on Windows.
**Model:** Sonnet.

### 8. Focus and key routing

- Knot focus moves native first responder to and from the web view; a click
  in the page focuses its leaf.
- A native key monitor sends keys through `KeyRouting`, and keys the keymap
  claims never reach the page. Keys of a sequence that stops matching are
  replayed into the page from their original native events.
- A focused web leaf handles the clipboard, select-all, and undo commands by
  sending them to the page.
- A key that arrives while the app is already borrowed goes to the page.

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

### 9. Overlays over the web view

- Track gpui overlay rectangles per window. When one starts to intersect a
  web view, request a snapshot while the live view still shows. Once it
  arrives, hide the live view and paint the snapshot. Restore the live view
  when the overlay closes.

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

### 10. `knot://` scheme and sandbox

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

### 11. Package assets

- A package's `assets/` folder served under its origin: from disk for
  installed packages, embedded for bundled ones.

**Implementation context:** `crates/knot-bundled` (`BundledSource` gains
assets, and its build helper embeds `assets/`); installed package discovery
under `src/app/extensions`; serving in the scheme handler from checkpoint 10.

**Validation:** build-helper and discovery tests; scheme tests for serving an
asset and rejecting paths outside the folder.
**Review gate:** the Try: page loads a script and an image from the personal
config's or a test package's `assets/`.
**Model:** Sonnet.

### 12. Resource roots

- `roots` in `create`; `knot://` URLs under a root read through resource
  providers; anything outside the roots is refused.

**Implementation context:** root checks go in `knot-model::web`; reads go
through the existing resource providers (see
[documents and persistence](../architecture/documents-and-persistence.md)).

**Validation:** model tests for root containment; scheme tests for reads.
**Review gate:** the Try: page shows an image from the workspace folder.
**Model:** Sonnet.

### 13. `network` entitlement and remote content

- `Entitlement::Network` with its consent summary; `remote: true` widens the
  CSP and requires the entitlement.

**Implementation context:** `crates/knot-model/src/extensions/package.rs`
(`Entitlement`), the consent and management surfaces that list entitlements,
and the CSP builder from checkpoint 10. Update D222 in the roadmap to say the
entitlement exists.

**Validation:** entitlement parsing and consent tests; host test for the
`EntitlementNotDeclared` rejection; CSP test.
**Review gate:** the Try: page with `remote: true` shows a remote image once
granted.
**Model:** Sonnet.

### 14. Documentation

- Move the lasting design into the architecture references (semantic UI and
  composite views, extension host for the API and entitlement) and record the
  engine choice and sandbox in `docs/decisions/platform.md` and
  `docs/decisions/extension-host.md`. Delete this plan.

**Model:** Sonnet.
