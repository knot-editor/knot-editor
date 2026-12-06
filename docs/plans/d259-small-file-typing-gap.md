# D259 — Close the small-file typing gap

Source: [roadmap D259](../roadmap.md). Measurements and the earlier profile:
[performance report](../reports/performance.md#typing-latency).

## Outcome

Typing in the 37 KB small file reaches the screen in about the time Zed,
Sublime Text, and VS Code take (25–32 ms median with `scripts/perf-latency.swift`),
down from about 57 ms. A permanent `knot::perf` frame trace shows, for each
key, when Knot handled it and which draws followed, so the next latency
regression can be located without a profiler.

## What is known

- gpui-pre 0.3.11 presents in the usual way: a triple-buffered `CAMetalLayer`,
  `presentDrawable` then commit, and transaction presents only while resizing.
  Zed uses the same renderer and gets about 31 ms. Knot's window options match
  Zed's: opaque, with a transparent title bar. So the gap is most likely in
  how Knot drives gpui, not in gpui's presenter.
- `CAMetalDisplayLink`'s `preferredFrameLatency` is ruled out.
- The profile has a first draw about 2 ms after the key and, for most keys, a
  second at 14–20 ms. If the probe's first changed frame comes from the second
  draw, that draw plus about two frames of presentation already adds up to the
  57 ms. That would make the report's "30 ms in presenting" a misreading.

## Design

- **Measure before fixing.** The fix is chosen from evidence collected in
  checkpoint 2, not guessed up front.
- **Permanent trace, Knot-side only.** `knot::perf` debug events, hidden by
  default, record the key's arrival, each editor render and paint (with the
  buffer revision, selection, and syntax/highlight generation it painted), and
  the end of each frame. They use the same monotonic mach clock as
  `perf-latency.swift`, which prints its post and frame times in that clock,
  so the two line up.
- **Drawable presentation times come from a temporary local gpui-pre patch**
  (an `MTLDrawable` presented handler), used during the investigation and
  never committed.
- **Fixes stay in Knot.** If the cause is inside gpui-pre, record the finding
  in the report and add a roadmap item rather than carrying a gpui-pre patch.

## Exclusions

- Large-file and long-line typing (already covered in the report), and
  terminal latency.
- An automated latency regression test: the probe needs a real display and
  screen capture, which CI lacks.

## Deferred decisions

- The concrete fix, decided at checkpoint 2's review gate.

## Checkpoints

### 1. ✅ Per-key frame trace

Done: `KNOT_LOG=knot::perf=debug` traces `key`, `render`, `paint` (revision,
selection, syntax generation), and `frame end` in the mach clock that
`perf-latency -v` prints as `post`/`frame`
([development](../development.md#application-log)). A first run showed two
renders and paints per key, the second 10–17 ms after the first, for the same
revision.

### 2. 🚧 Locate the missing time

Deliverables, all uncommitted except the report and the plan:
- a local gpui-pre patch logging each drawable's presented time and GPU
  completion;
- a minimal gpui-pre text app in the scratchpad, measured with the probe as a
  baseline;
- Knot traces lined up with probe runs.

Answer these questions:
- which draw carries the visible edit;
- what triggers each later draw;
- how long it is from commit to presentation;
- whether Knot's first draw lacks the edit, or is presented late.

Commit the findings to the report's "Where Knot's typing time goes" section,
replacing the "30 ms in presenting" paragraph if it turns out wrong. Rewrite
checkpoint 3 below around the cause.

Validation: report numbers come from at least 10 presses after warmup, using
the report's method.

Review gate: the user reviews the findings and agrees on the fix, or, if the
cause is in gpui-pre, on the roadmap item that replaces checkpoint 3.

**Implementation context:** patch through a `[patch.crates-io]` entry
pointing at a local copy of `gpui-pre-apple` (`src/metal_renderer.rs`,
`draw`, around `presentDrawable`). Revert it before committing. Profiling
recipe: the report's samply commands and `scripts/perf-profile.py`. Suspects
to check: a draw that lags behind the edit (the caret, the highlight layer, or
the background reparse finishing), deferred work in the typing path
(`TypedTextRouter`/`TypedTextObserver` in
`src/app/product/key_hold.rs`, `cx.defer` in `src/app/editor.rs`), and
redraws the edit triggers in breadcrumbs, the gutter, or the status bar.

**Model:** Opus (diagnosis across gpui presentation and Knot's draw scheduling).

### 3. Draw each edit once before it is committed

Proposed at checkpoint 2's gate. The cause, in the report's "Where Knot's
typing time goes": about 17 ms is gpui-pre's `CAMetalDisplayLink`
presentation, which only a gpui-pre change can remove, and about 10 ms is
Knot drawing an edit's frame twice before committing it. This checkpoint
takes the Knot share; the gpui-pre share becomes a roadmap item (report it
upstream with the minimal app's numbers, and adopt the fix with the next
gpui-pre upgrade).

Deliverables: no redraw for a change that changes nothing visible:
decorations replaced with the same set (in particular word-highlight's clear
after every edit when nothing is shown), and status bar and window title
updates that leave them as they were. Tests that pin each (no notify or
window refresh for such a change). New Knot rows in the report's small-file
table, at the same window size and setup.

Validation: the focused tests above; `just check`.

Review gate: the user runs the checkpoint 1 probe command against the release
build and compares the result with the report's other editors.

**Implementation context:** decorations: `EditorState::set_decorations`
(`crates/knot-model/src/editor/decorations.rs`) and `Editor::set_decorations`
(`src/app/editor.rs`), which notifies unconditionally; word-highlight's
`update` in `extensions/@knot/word-highlight/src/extension.ts` sends `[]`
whenever `shown` is `undefined`. Status bar: the `ApplicationStatusBar`
observer in `KnotWindow::observe_extension_host`
(`src/app/product.rs`), which refreshes the window. Window title: the
`ApplicationWindowTitles` observer there, fed by `@knot/projects`'
`windows.setTitle`. Measure with `KNOT_LOG=knot::perf=debug` and
`perf-latency -v`: a press should show one `render`/`paint` before its first
commit.

**Model:** Opus (frame-scheduling changes risk visible regressions elsewhere).
