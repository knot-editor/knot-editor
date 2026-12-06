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

### 1. 🚧 Per-key frame trace

Deliverables: `knot::perf` debug events for key arrival (the keystroke
intercept and `insertText:` input), editor render and paint, with the buffer
revision, selection, and syntax/highlight generation painted, and frame end.
Times come from the shared mach clock. `perf-latency.swift` prints each
press's post time and its first changed frame's time in the same clock.
`docs/development.md` explains how to line the two up.

Validation: unit tests for the trace helpers in `knot_model::perf` (event
fields, clock). An app test that typing a character emits a key event and then
a paint event carrying the new revision, using a captured tracing subscriber.

Review gate: run `KNOT_LOG=knot::perf=debug target/release/knot <file>` while
running `swiftc -O scripts/perf-latency.swift -o /tmp/perf-latency && /tmp/perf-latency -v knot 10`,
and check that each press's events and frame times line up.

**Implementation context:** add the helpers next to `milestone` in
`crates/knot-model/src/perf.rs`. Hook key arrival in
`intercept_keys` (`src/app/product/key_routing.rs`) and
`EditorView::replace_text_in_range` (`src/app/editor/input.rs`), render in
`EditorView::render` (`src/app/editor/paint.rs`, beside the existing
`on_next_frame` milestone), paint in the editor element's paint in the same
file, and frame end through `window.on_next_frame`. The probe's
`press`/`measure` live in `scripts/perf-latency.swift`. Logging setup and the
`knot::perf` filter: `docs/development.md`.

**Model:** Sonnet.

### 2. Locate the missing time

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

### 3. Fix and re-measure

Deliverables: the Knot-side fix identified in checkpoint 2, with tests that
pin the behavior it changes (for example, which frame carries an edit, or that
typing schedules no extra draw). New Knot rows in the report's small-file
table, at the same window size and setup.

Validation: the focused tests above; `just check`.

Review gate: the user runs the checkpoint 1 probe command against the release
build and compares the result with the report's other editors.

**Implementation context:** set at checkpoint 2.

**Model:** Opus (frame-scheduling changes risk visible regressions elsewhere).
