# D237 — Performance pass

Source: [roadmap D237](../roadmap.md), part of the [launch plan](launch.md).
Related: [benchmarks](../reports/benchmarks.md) (model-level Criterion suite),
[workbench startup](../architecture/workbench-and-lifecycle.md#product-application-launch),
[application log](../decisions/platform.md#application-log).

## Outcome

Before the public launch, Knot has numbers for what someone feels while
working in it: typing latency, very large files, a large repository, and how
it holds up after a long session, plus a single startup comparison for first
impressions. Those numbers sit next to Zed, Sublime Text, and VS Code.
Whatever stands out gets fixed, and every fix gets a guard against regressions.

## Design

- **Measure first, then decide on fixes.** Checkpoint 2 produces a report
  only. Which findings become checkpoints in this plan and which become
  roadmap items (such as a large-file mode) is decided together at its review
  gate. There are no target numbers up front; the other editors set the bar.
- **Small permanent instrumentation.** Startup and document-open milestones
  are `tracing` events under one target (`knot::perf`) carrying the time since
  process start. An environment switch quits the app once the focused window
  has painted its first frame, so `hyperfine` can time `knot [path]`
  repeatably. A `just` recipe wraps this, like `walk-bench` and `grep-bench`.
- **Hotspots** are found with samply (or Instruments) on a release build. No
  profiler integration is built into Knot.
- **Comparisons** use one outside method for every editor, scripted so that
  only editor setup is manual. `just perf-latency <app>`
  (`scripts/perf-latency.swift`) posts system key events to the app's window
  and times each one to the window's next frame captured with ScreenCaptureKit
  (accurate to one 120 Hz frame, leaving out keyboard hardware lag). The same
  approach times launch to readable content, plus `hyperfine` where an editor
  can be timed to completion. Memory is read with `footprint`. Methods and
  editor versions go in the report.
- **No timing in CI**, because it's too noisy. Each fixed hotspot gets a
  Criterion bench in the existing suite or a focused test at the lowest
  boundary that catches it. The instrumentation and recipes stay so the report
  can be re-run.
- **Measurement isolation.** Runs use a throwaway profile, never the user's
  session, state database, or launch socket.

### Cases

- **Startup** (warm cache), one comparison only: an empty session and
  `knot <file>` launching straight into a file. No deep dive; a cost that
  stands out becomes a roadmap item.
- **Typing latency**: keystroke to glyph in a small file, in a large
  highlighted file, and with completion and other extension activity running.
- **Large files**: generated 10 MB and 100 MB source files, plus a minified
  file whose single line is several MB. For each: time to open (readable and
  highlighted), typing, scrolling top to bottom, find, and memory.
- **Large repository**: something the size of the Linux kernel (about 80k
  files). Measure time until the file index is ready, file-picker queries,
  workspace text search, and Git status and change gutter on open.
- **Long session**: a working day's soak with many files open, edits, a
  terminal, and searches, scripted where Knot's own commands allow and manual
  otherwise. Memory (`footprint`) and typing latency at the start and the end,
  plus whatever grows in between (extension isolates, recovery and state
  databases).

### Exclusions

- A harness inside Knot that measures input-to-paint latency. The outside
  probe measures every editor alike; an inside harness is added only if the
  probe shows a real problem.
- A restored-session startup case (`KNOT_PERF_PROFILE` keeps it possible).
- JetBrains IDEs (hard to compare like for like), Emacs, and other editors.
- Cold-cache startup and files of 1 GB and larger, unless checkpoint 4 shows a
  reason to cover them.
- Linux and Windows measurements (the allocator question is [D257](../roadmap.md)).

### Deferred decisions

- Which findings of checkpoint 4 get fixed here and which go to the roadmap.
- Whether very large files need a degraded mode (no syntax, no wrapping) or a
  size limit.

## Checkpoints

### 1. Startup and open instrumentation ✅

Milestones are `knot_model::perf` events (target `knot::perf`, off in the
default log filter, see [development](../development.md)); the focused
window's first frame and the `KNOT_PERF_QUIT` switch are in
`src/app/perf.rs`. The switch also waits for a frame showing each file the
launch named, but not for its first parse. `just perf-fixtures` writes the
fixtures to `<target>/perf/fixtures`; `just perf-startup [path]` times
launches in a fresh profile per run, copying `KNOT_PERF_PROFILE` in when set.

Findings for checkpoint 2: opening one file reads it twice; on the first run
an empty session took about 960 ms to its first frame, about 670 ms of it in
config and extension admission.

### 2. Measure and report ✅

[Performance report](../reports/performance.md): `just perf-latency <app>`
(`scripts/perf-latency.swift`) times keystroke to frame from outside any
editor; typing in a small file is measured for all four editors and in a
10 MB file for Knot and Zed, with samply profiles of both Knot runs.
Measurement stopped there at the review: the large-file finding needs fixing
before more cases are worth measuring. One run per editor, with setups not
evened out (Vim modes, caret positions), was enough to rank.

Findings and where they went: typing in a 10 MB file takes about 640 ms a
key and drops highlighting (checkpoint 3); small-file typing is about 30 ms
slower than the other editors, after the main thread is done
([D259](../roadmap.md)); startup and the double read wait for checkpoint 4.

### 3. Large-file typing ✅

Typing in the 10 MB fixture comes back to small-file latency and keeps its
highlighting.

- Confirm the cause ✅: not the root's 140,000 children (a clean tree
  answers the visible queries in about 100 µs at any size). The probe's `a`
  before the first `fn` makes tree-sitter-rust's error recovery nest the rest
  of the file one level per function, 140,000 levels deep; every query near
  the top walks that chain, past about 65,000 levels tree-sitter's query
  cursor returns no captures (the lost highlighting), and the reparse takes
  about 10 s.
- Reject a parse that nests an error more than 1,000 levels deep; the layer
  keeps its edited previous tree and the text counts as parsed until the
  next edit ✅.
- A commit cancels a running reparse, so the next starts from the current
  text; a first parse is never cancelled and is rebased as before ✅.
- Benches `syntax_50k_rust/highlights_after_top_level_error` and
  `fold_starts_after_top_level_error`: 3.8 ms and 3.0 ms before, 82 µs and
  43 µs after ✅.

Validation ✅: `just perf-latency knot` on the 10 MB fixture went from about
635 ms median a press to 69 ms (`a`) and 48 ms (Backspace), with highlighting
intact; in the report, and the benches in `benchmarks.md`.

Implementation context: the paint path is `EditorView::cache_syntax`
(`src/app/editor/layout.rs`) → `SyntaxState::highlights`
(`crates/knot-model/src/syntax.rs`), and `EditorState::fold_marks` →
`SyntaxState::fold_regions_starting_in` (`crates/knot-model/src/syntax/fold.rs`).

### 4. Remaining measurements

The cases checkpoint 2 left out, measured with the same probe and recipes:
the 100 MB and minified files, the large repository (the kernel clone in
`~/src/linux`), the long session, and the startup comparison. Re-measure
the 10 MB file with the checkpoint 3 fix in place. Startup and the double
read on open (found in checkpoint 1) are ranked here with the rest.

Implementation context: the file index lives in `src/app/file_index.rs` over
`knot-model`'s workspace index; text search uses the code timed by
`grep-bench`; Git is under `knot-ext-vcs` and
[version control](../architecture/version-control.md). Profile with samply
as in the report (launch Knot directly, not through `env`).

Review gate: decide which new findings become checkpoints 5+ and which go to
the roadmap. Each fix checkpoint states the before and after numbers, adds
its Criterion bench or focused test, and updates the report (and
`benchmarks.md` when it adds a bench).
