# D237 — Performance pass

Source: [roadmap D237](../roadmap.md), part of the [launch plan](launch.md).
Related: [benchmarks](../reports/benchmarks.md) (model-level Criterion suite),
[workbench startup](../architecture/workbench-and-lifecycle.md#product-application-launch),
[application log](../decisions/platform.md#application-log).

## Outcome

Before the public launch, Knot has numbers for what a new user tries first:
how long it takes to start, how it handles very large files, and how it handles
a large repository. Those numbers sit next to Zed, Sublime Text, and VS Code.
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
- **Comparisons** use one outside method for every editor: a 60 fps screen
  recording, counting frames from launch to readable content, plus
  `hyperfine` where an editor can be timed to completion. Memory is read with
  `footprint` / Activity Monitor. Methods and editor versions go in the report.
- **No timing in CI**, because it's too noisy. Each fixed hotspot gets a
  Criterion bench in the existing suite or a focused test at the lowest
  boundary that catches it. The instrumentation and recipes stay so the report
  can be re-run.
- **Measurement isolation.** Runs use a throwaway profile, never the user's
  session, state database, or launch socket.

### Cases

- **Startup** (warm cache): an empty session; a restored session with about
  10 tabs across two windows; and `knot <file>` launching straight into a file.
- **Large files**: generated 10 MB and 100 MB source files, plus a minified
  file whose single line is several MB. For each: time to open (readable and
  highlighted), typing, scrolling top to bottom, find, and memory.
- **Large repository**: something the size of the Linux kernel (about 80k
  files). Measure time until the file index is ready, file-picker queries,
  workspace text search, and Git status and change gutter on open.

### Exclusions

- A scripted harness that drives the real app and measures input-to-paint
  latency. It's added only if checkpoint 2 shows typing latency is a real
  problem.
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

### 1. Startup and open instrumentation

Deliverables:

- ✅ `knot::perf` milestone events: process start, logging installed,
  application created, personal config and extension admission done, startup
  windows committed, focused window's first frame painted. Document open: file
  read, buffer built, first parse done, first frame showing the document.
- ✅ A quit-after-first-frame environment switch, read once at startup.
- ✅ `just perf-fixtures` generates the large-file fixtures (10 MB and 100 MB
  source, minified single line) into the shared target folder.
- ✅ `just perf-startup [path]` builds release, prepares a throwaway profile, and
  runs `hyperfine` over launch-to-first-frame; `KNOT_LOG=knot::perf=info`
  shows the milestone breakdown of one run.

Scope decisions:

- The clock and events live in `knot_model::perf` so `load_resource_kind` can
  log `file read`; the window frame and the quit switch (`KNOT_PERF_QUIT`) are
  in `src/app/perf.rs`. The default log filter turns `knot::perf` off.
- Files open after the window's first frame, so the switch also waits for a
  frame showing each file the launch named. It does not wait for the first
  parse: a large file's background parse is read from the breakdown of a run
  without the switch.
- `KNOT_PERF_PROFILE` names a prepared profile (for the restored-session
  case) that the recipe copies in before each run; quitting records windows,
  so every run starts from a fresh copy.
- Every `load_resource_kind` logs `file read`; opening one file reads it twice
  (seen at startup), which checkpoint 2 looks into.

Validation: unit tests for the quit switch parsing and the milestone timing
helper; a product test that the first-frame milestone fires once for the
focused window and triggers the quit when the switch is set.

Review gate: `just perf-fixtures`, `just perf-startup`, and
`just perf-startup <fixture>` run and print sensible numbers;
`KNOT_LOG=knot::perf=info` on one run shows the breakdown; `just check` passes.

Implementation context:

- Entry: `src/app/mod.rs` `run` (process start, before and after
  `logging::install` and `create_application`); `src/app/logging.rs` for the
  filter (`KNOT_LOG`).
- Startup completion: `src/app/product/launch.rs` `finish_product_startup` and
  `open_launch_windows` (the latter ends with `host::launched` and
  `cx.activate`); extension admission in
  `src/app/extensions/host.rs`.
- First frame: the window's render path in `src/app/workbench.rs` /
  `layout_view.rs`; use a gpui `on_next_frame`-style hook from the focused
  window after startup commits, not a check inside painting.
- Document open: `src/app/documents.rs` and the open path through resource
  providers in `knot-model`; first parse in `crates/knot-model/src/syntax.rs`.
- Profile isolation: every user path comes from `directories::ProjectDirs`
  (`record_store.rs`, `recovery.rs`, `logging.rs`, `extensions/storage.rs`,
  `personal_config.rs`). On macOS that follows `$HOME`, so the recipe can point
  `HOME` at a temporary profile, which also moves the launch socket. Verify
  this before adding any new override.
- Recipes: mirror `walk-bench` / `_grep-bench` in `justfile` (target dir via
  `cargo metadata`, `hyperfine` with warmup). Fixture generation can reuse the
  unit shapes in `crates/knot-model/src/large_documents.rs` at a larger repeat
  count via a `knot-model` example, like `walk_bench`.

### 2. Measure and report

Deliverables:

- `docs/reports/performance.md`: machine, editor versions, and method; every
  case above for Knot, Zed, Sublime Text, and VS Code; Knot's milestone
  breakdowns; samply findings for the slow cases.
- A ranked list of findings, each with its measured cost and a suggested fix
  or roadmap item.
- `docs/development.md` links the report and the new recipes.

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
