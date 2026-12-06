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

### 2. ✅ Locate the missing time

Done: the findings are in the report's
[Where Knot's typing time goes](../reports/performance.md#where-knots-typing-time-goes).
About 17 ms is gpui-pre presenting through a `CAMetalDisplayLink` that
recent frames keep warm; about 10 ms is Knot drawing an edit's frame twice
before committing it. Measured on the built-in 120 Hz display (the LG was not
connected), with a local gpui-pre patch and gpui-pre's `input` example as the
baseline, neither kept.

### 3. Dropped

Agreed at checkpoint 2's gate: the Knot share is uncertain (removing the
decorations redraw alone made no measurable difference), so the gpui-pre fix
becomes D274 and the redundant redraws D275, at lower priority.
