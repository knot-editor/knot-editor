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
- Cold-cache startup and files of 1 GB and larger, unless checkpoint 2 shows a
  reason to cover them.
- Linux and Windows measurements (the allocator question is [D257](../roadmap.md)).

### Deferred decisions

- Which findings get fixed here and which go to the roadmap (checkpoint 2
  review).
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

### 2. Measure and report

Deliverables:

- `docs/reports/performance.md`: machine, editor versions, and method; every
  case above for Knot, Zed, Sublime Text, and VS Code; Knot's milestone
  breakdowns; samply findings for the slow cases.
- A ranked list of findings, each with its measured cost and a suggested fix
  or roadmap item.
- `docs/development.md` links the report and the new recipes.

Progress: small-file typing latency is measured for all four editors ✅ (in
the report); one run each is enough to rank, so setups were not evened out.
Knot's typing run is profiled ✅; the frame-latency setting is ruled out, and
the cause of the presentation gap is still open.

Validation: none beyond reproducibility; the report names the commands that
produced each number.

Review gate: read the report together and decide which findings become
checkpoints 3+ here and which become roadmap items. Update this plan before
starting any fix.

Implementation context:

- Report shape: mirror `docs/reports/benchmarks.md` (stated machine and date,
  tables, a reproduce line per section).
- Large repo: clone the Linux kernel outside the workspace; the repo is never
  vendored. The file index lives in `src/app/file_index.rs` over
  `knot-model`'s workspace index; text search uses the code timed by
  `grep-bench`; Git is under the VCS packages (`knot-ext-vcs`) and
  [version control](../architecture/version-control.md).
- Profiling: `samply record` on the release binary with the throwaway profile
  from checkpoint 1.

### 3+. Fixes

Added at the checkpoint 2 review. Each fix checkpoint states the before and
after numbers, adds its Criterion bench or focused test, and updates
`docs/reports/performance.md` (and `benchmarks.md` when it adds a bench).
