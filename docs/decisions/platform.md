# Platform and UI decisions

The UI framework, platform targets, headless view state, test seams, and window chrome. The [decisions index](../decisions.md) lists every topic, and the
[documentation guide](../README.md#decisions) sets the entry rules.

## Platform and UI

Use gpui through public APIs so the editor and shell share a framework rather
than maintaining a separate renderer. Its macOS text path passed styled,
viewport-culled text, selection, IME geometry, annotation, split-pane, Arabic,
CJK, emoji, long-line, and large-file fixtures. Public bidirectional-text
limitations require Knot's RTL alignment and logical-index mapping.

In separate rendering-primitive benchmarks on Apple M1 Pro/macOS release builds,
Skia had lower p50 times on every fixture but higher and less predictable p99
spikes. Those measurements did not compare complete frameworks; gpui met the
product bar, so iced and floem were not evaluated.

macOS is the initial dogfooding platform. Windows 11 passed local startup,
config, editing, persistence, commands, terminal, and protected-closure checks
on one desktop session. Linux passed limited framework and native smoke checks
on Omarchy/Hyprland Wayland. These establish bounded local evidence, not
broad platform certification. The full test suite runs on macOS and Windows
nightly in their own pipelines, which gate only the respective platform's
release, never each other.
Local macOS packaging stays independent of signing and
distribution credentials.

Reference: [workbench and lifecycle](../architecture/workbench-and-lifecycle.md).

## Crate boundaries

The gpui boundary is enforced by the compiler: a workspace whose text,
transport, extension-runtime, and model crates cannot see gpui, rather than a
convention inside one crate. `knot-protocol` sits below both `knot-model` and
`knot-host` so the model can use transport types without depending on V8.
`knot-model` holds code that takes plain data and returns results as data, so
its tests are plain `#[test]`s and double as the second consumer of every API;
an API that a plain test cannot call without imitating gpui is redesigned. Knot
owns key, color, and string vocabulary and converts at the view edge only, and
workbench tabs hold identities with the window owning the views. No
Knot runtime abstraction over spawn, notify, observe, or globals was added:
nothing measured needed one, and it would duplicate gpui's own. The gpui
application is instead a thin shell: with one framework and one
implementation, an abstraction would copy gpui's shape without easing a
migration, whereas behavior in model functions leaves a port only the views
and a mechanical shell to rewrite.

Bundled packages are compiled in domain group crates and injected into a
library-only `knot` as `&'static [BundledSource]` by the `knot-app` binary. Cargo
recompiles every dependent of a changed crate, so any edge from the library
(even a dev-dependency) to compiled extension output would rebuild the library
and its test binary on a TypeScript edit. One crate per package is too fine and
one crate for all too coarse; per-package fingerprints in `OUT_DIR` rerun `tsc`
only for changed packages. Extension tests are integration tests against the
real editor and packages, never stubs.

Warm debug rebuilds after touching one file, before and after the split:

| | editor file | vim `main.ts` | core `lib.rs` | tests |
| --- | --- | --- | --- | --- |
| Before | 3.3 s | 4.0 s | 3.5 s | 23 s |
| After | 2.8 s | 1.4 s | 3.4 s | 12.5 s |

A clean build could not be measured. The gain is the Vim edit and the test
loop; an editor-file rebuild is dominated by the gpui shell and barely moved.

References: [architecture](../architecture.md#system-map) and
[development](../development.md).

## gpui and native widgets

Knot depends on the official `gpui` and `gpui_platform` crates from
crates.io, at exact versions upgraded together. Before gpui moved to its own
repository, Knot used `gpui-pre`, weekly snapshots of Zed's gpui, because
Zed's crates.io release was a year behind. On Apple M1 Pro the swap to the official crates left the full suite at 30.4 s
(30.4 s before) and the release binary at 145.9 MB with debug info (+0.02%).
The official macOS platform presents through a `CADisplayLink`, which removed
the 30 ms presentation delay of `gpui-pre`'s `CAMetalDisplayLink`
([report](../reports/performance.md#where-knots-typing-time-goes)). Only the `knot-app` binary links the
platform crate: gpui's macOS constructor scans the executable's directory
for a bundle, and with `target/debug/deps` full of stale files every linked
test binary paid for it at load, taking the suite to 105 s.

Knot paints its own leaf widgets (tooltips, buttons, checkboxes, icons, and
popup menus) from the design system and theme keys, and builds only those it
uses. gpui-component is rejected: it pinned an exact `gpui-pre`, which blocked
moving to the official `gpui` crate; it needs a bridge table from its color
fields to native keys, whose unmapped fields keep colors no Knot theme sets;
and Knot used only a handful of its widgets. Its dock, code editor, `Input`,
and theme registry never fit: Knot's workbench, editor, terminal, pickers,
and key routing are product state that runs without a window, and windows
without a native window and package tests drive its `TextInput`.

Knot's keymap matches every key first; a focused popup menu gets only the
keys the keymap leaves. Letting gpui dispatch first would let a widget's
bindings shadow global and extension bindings, and the keymap is the one
place users and extensions change keys.

References: [architecture](../architecture.md#system-map),
[commands](../architecture/commands.md#keymaps), and
[semantic UI](../architecture/semantic-ui.md#themes-and-color-keys).

## Views and extension UI

Share text and contributions through buffer models; keep interaction per view.
Surface-specific semantic data lets extensions customize behavior without
blocking native painting. Knot plans no general widget tree for packages:
content that needs a browser engine, such as rendered Markdown, gets a web
view surface that knows nothing of the content it shows.

Vertical movement measures display cells rather than a shaped x, so movement
needs no window, editor state and its commands run headless, and tests check
what users get, since the gpui test platform never shapes real text. The cost
is a cell's drift beside proportional fallback glyphs and on right-to-left
lines, which Knot's monospace text rarely shows.

References: [semantic UI](../architecture/semantic-ui.md) and
[editor views](../architecture/editor-and-languages.md#editor-views).

## Test seams

Tests run the code that ships: behavior a test replaces is injected as a value
or trait object, never selected by a test gate, which would leave users running
a branch no test covers. Windows are the case with the most state, so showing,
activating, and ending one go through a `WindowHost`: the product compiles only
`NativeWindows`, and the headless host lives in the test driver. Branching on
whether a window is headless inside the window code was rejected for the same
reason as any gate.

Work that tests bound is counted as `tracing` events, which the application
already emits for performance traces. Counter fields in production structs were
rejected: they ship only for tests, and each new count changes the struct and
its accessors.

References: [windows](../architecture/workbench-and-lifecycle.md#windows) and
[development](../development.md).

## Web views

A web view is a wry child view on the gpui window's raw handle, using the system
engine: WKWebView, WebView2, and WebKitGTK on X11. Chromium (CEF) was rejected
for its size. WebKitGTK cannot embed in a Wayland gpui window, so Wayland needs
a second backend that paints an offscreen page (D273). `gpui-webview`, the
maintained successor of gpui-component's web view, was rejected: it links gpui's
platform crate into the `knot` library, and Knot still needed its own frame-end
hiding, keyboard hand-off, key monitor, and edit commands around it. Its
platform code is the reference for the Windows and X11 work. `knot-webview` owns
wry without gpui; the policy that needs no window lives in `knot-model::web`.

A native view paints above gpui, so overlays over a page show a snapshot of it.
On macOS `takeSnapshot` returns in 9–18 ms and encoding adds 1–2 ms, which hides
the live view for about one frame, fast enough for completion. A local key
monitor decides each key through the window's routing in under 2 ms, so the
keymap sees keys before the page.

Pages are served over a custom scheme with a content security policy instead of
loading `file:` or inline HTML, so a page cannot reach the disk except through
the package's assets and the roots it was granted. Remote content needs the
`network` entitlement, which `fetch` (D222) reuses.

References: [workbench and lifecycle](../architecture/workbench-and-lifecycle.md#composite-views)
and [extension host](../architecture/extension-host.md#extension-web-views).

## Product window chrome and failure notices

A window shows only Knot's own surfaces. The prototype toolbar duplicated
commands, menus, and keys, so none returned as a fixed command bar. The
toolbar row holds only navigation widgets that packages contribute as
status items with a toolbar placement (the project name, a search button),
which reuses the status registry instead of adding a second contribution model.
The window's look, IntelliJ's Islands (rounded cards on a darker window
background), is a set of theme values with setting overrides rather than a
layout mode or a hard-coded style, so a flat theme needs no code and a user can
reshape any theme.
Native failures with no other visible effect raise a notice in the window
where the operation ran. The prototype's free-form status string was easy to
miss and the next message overwrote it; an OK-only native prompt interrupted
typing for something the user could not act on and left no trace once
dismissed, while the Notifications panel keeps a notice. Native prompts remain
only where the user must choose. Success notices were dropped where their
effect is visible. A command's outcome, such as a success or "Nothing to
stage.", is a message that replaces the previous one and times out, with no
severity, actions, or history, so it never reaches the Notifications panel;
notices are for what the user should be able to find later. Extension calls get failures as results, so a package
decides whether to tell the user. A failed package startup opens the startup
report, because nothing else passively shows that a package failed.

Reference: [workbench and lifecycle](../architecture/workbench-and-lifecycle.md#product-application-launch).

## System notifications

A notice reaches the system's notification center only if its raiser asks,
rather than by severity or for every notice: a system notification interrupts
work in another app, so it is kept for what the user may be waiting for.
Outcomes shown as messages never qualify, so a successful commit or push stays
silent; turning them into notices would add a popup and a history entry to
every success. One switch covers them all, as in IntelliJ, since few notices
qualify; settings per source or severity were rejected.

Notifications are sent only while no Knot window is active, because popups
serve the user inside Knot, even for another of its windows. A visible terminal
then counts as unseen, as in Zed. Notifications have no buttons: a click opens
the place where the user can act. The notice store stays the only record, so a
click looks its notice up there instead of keeping a second state in step.
gpui's own notification API delivers on all three platforms, without another
dependency.

Reference: [notifications](../architecture/workbench-and-lifecycle.md#notifications).

## Command-line launcher

The running editor is the only long-lived process: it owns the launch socket,
which goes away when it quits, and a `knot` that reaches it forwards its paths
and exits. A separate daemon would be a second process to start, upgrade, and
stop for no capability the editor lacks. One socket serves every build, so a
`cargo run` forwards to an installed Knot; a socket per build would let two
Knots share the state database, and quitting the installed one is cheap.

Cold start from the bundle goes through `open -a`, as VS Code's `code` does, so
LaunchServices starts Knot as a normal app rather than a child of the shell that
dies or logs with it. Forking or respawning detached was rejected: it means
re-creating the process after a platform application exists and reimplementing
what LaunchServices already does. A loose binary stays in the foreground, which
keeps logs and Ctrl-C for `cargo run`. The transport is `interprocess` local
sockets on a plain listener thread; a tokio runtime would serve only this
listener.

On Windows the editor is a GUI-subsystem program, so Explorer and the Start
menu open no console, and a separate console-subsystem launcher owns the
terminal, as VS Code's `code.cmd` does. Attaching the GUI editor to its
parent's console was rejected because that breaks piping and redirects. The
launcher is an `.exe` named `knot` in a `bin` folder rather than a `.cmd`,
because `PATH` lookup prefers `.exe`.

Paths open in the window that already holds their project rather than always in
a new window, because `knot file` from inside a project means that project.
The install command links to the running executable instead of copying it, so
upgrading the app in place keeps the command valid without reinstalling.

Reference: [workbench and lifecycle](../architecture/workbench-and-lifecycle.md#product-application-launch).

## Nightly distribution

Nightly builds ship as unsigned GitHub prereleases installed through a
versioned Homebrew cask in a separate tap. The app is ad-hoc signed and the
cask clears its quarantine attribute, which keeps Gatekeeper from refusing it
until sharing beyond those machines calls for Developer ID signing and
notarization (D035).

The cask template lives in this repository so its shape goes through review
here, and the workflow pushes the rendered file to the tap rather than
submitting to `homebrew/cask`. One build identity, `KNOT_VERSION`, serves
nightlies and the future stable channel; a second version scheme for one binary
was rejected. Builds are Apple Silicon only; Intel and universal builds wait
for a machine that needs them.

Reference: [development](../development.md#nightly-releases).

## Application log

`tracing` is the one logging API; gpui's `log` records reach it through
`tracing-subscriber`'s `tracing-log` feature, so a platform failure such as a
font that fails to load lands in the file with no Knot code. A rotating file in
the platform log directory is the sink, because stderr is lost when Knot starts
from the Dock. An in-memory ring buffer with a viewer was rejected: Open Log
shows the file as an ordinary document, so a viewer needs no new surface.
Rotation runs at startup only, which avoids a rotating writer and accepts that
a long `debug` session grows one file past its cap.

A record's target is static, so extension `console` output uses one target,
`knot::extension`, with the package as a field. Warnings the user can fix in
their settings or install use the target `knot::config`. Each site also raises
a notice itself, so the log stays a plain `tracing` sink with no bridge that
turns records into notices.

Failures are logged, never routine calls, and none raises a notice. Knot's
records about a package use `knot::extensions`, leaving `knot::extension` to the
package's own `console`; each names the package and the task the turn was
serving, and the host logs an uncaught exception where the stack is known.
Native I/O whose `Result` nothing else reports logs at `warn` on its
subsystem's target. Records are neither deduplicated nor rate limited: a
provider that fails on every keystroke is rare enough to accept.

Reference: [development](../development.md#application-log).

## Performance measurement

Knot is compared with other editors from outside: scripts post system key
events and capture the editor's window with ScreenCaptureKit, timing keystroke
to frame and launch to settled content the same way for every editor, and read
memory as `phys_footprint`. An input-to-paint harness inside Knot was rejected
because it cannot measure the others; one is worth adding only if the outside
probe shows a problem it cannot locate. Startup and document-open milestones
are `tracing` events, so the same build is profiled without a special mode.
Timing does not gate CI, which is too noisy for it; a fixed hotspot gets a
Criterion bench or focused test at the lowest boundary that catches it.

Reference: [development](../development.md),
[performance](../reports/performance.md).

## Build directory size

Cargo never deletes old build output, and a shared debug directory passed
100 GB within days, which ruled out working in two worktrees. Dependencies
build without debuginfo, while workspace crates keep line tables for
backtraces. `dev` and `test` share one profile, since separate ones would build
every dependency twice.

Knot's own Node script removes what is stale: `cargo-sweep` 0.7.0 cleans
nothing in Cargo 1.100's build layout, Cargo's `-Z gc` is nightly-only, and
neither removes the object files that incremental compilation leaks with
unpacked debuginfo on macOS (rustc #161824). Packed debuginfo would avoid the
leak but runs `dsymutil` on every link, and turning incremental compilation off
slows every edit. Dynamic linking would shrink the test binaries, but is
incompatible with `inventory`'s link-time sections across crates.

Sharing a build directory between worktrees stays a local setting: a committed
one would impose one folder layout on every contributor and CI.

Reference: [development](../development.md).
