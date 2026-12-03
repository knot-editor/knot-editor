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

The cause was not the root's 140,000 children but the probe's edit: an `a`
before the first `fn` makes tree-sitter-rust's error recovery nest the rest
of the file 140,000 levels deep, which every query walked and which made the
query cursor return nothing. Knot now rejects such parses and cancels a
running reparse on a new edit ([core and
buffers](../architecture/core-and-buffers.md)); the
`*_after_top_level_error` benches went from 3.8 ms and 3.0 ms to 82 µs and
43 µs ([benchmarks](../reports/benchmarks.md)). Typing in the 10 MB file went
from about 635 ms a key to 69 ms (`a`) and 48 ms (Backspace) median, with
highlighting intact ([report](../reports/performance.md)). Not explained:
`a` presses there run about 20 ms slower than Backspace and repaint the whole
editor.

### 4. More measurements ✅

Knot alone ([report](../reports/performance.md)): open time, highlighting,
memory, and typing for the 100 MB and minified files, startup, and the
kernel's file walk and text search. Measuring stopped at the review, as in
checkpoint 2, on two findings: the minified file makes Knot unresponsive
(checkpoint 7), and large files use far too much memory, 736 MB with the
10 MB file open (checkpoints 5 and 6). Launching the other editors from a
script was refused by the session's permission check; what was not measured
moved to checkpoint 8.

Each fix checkpoint states the before and after numbers, adds its Criterion
bench or focused test, and updates the report (and `benchmarks.md` when it
adds a bench).

### 5. Large-file memory breakdown ✅

Measured headless with `just syntax-memory <file>`
([report](../reports/performance.md#where-large-file-memory-goes)): of the
560 MB the 10 MB file adds, 483 MB is tree-sitter's whole-file tree (about
100 bytes a node, 22–47 bytes per source byte), 26 MB text and buffer, and
about 40 MB app-side by difference. Node size is tree-sitter's, so the fix
is not to hold a whole-file tree for large files (checkpoint 6).

### 6. Windowed parsing for large files ✅

Above 1 MB the root layer parses only around what editors show ([core and
buffers](../architecture/core-and-buffers.md#syntax-state)). In the app
([report](../reports/performance.md#large-files)) the 10 MB file went from
736 MB and 2.5 s to highlight to 251 MB and 0.98 s, the 100 MB file from
5.4 GB and 16.9 s to 625 MB and 1.04 s; splits and scrolling were checked
by hand. `syntax_windowed_rust/rewindow` guards it
([benchmarks](../reports/benchmarks.md)); the rest of the suite was
unchanged. Left: asking for every fold region of the 100 MB file reads the
whole text (about 270 MB at the peak).

### 7. Long lines ✅

The profile showed the main thread collecting the line's 5M glyphs twice a
frame to place the caret. Following VS Code, an unwrapped line shows its
first 10,000 bytes ([decision](../decisions/editing.md#zoom-text-size-and-soft-wrap),
[editor views](../architecture/editor-and-languages.md#editor-views)); rows
read and highlight only their own bytes, the syntax window works inside one
line, and soft wrap rewraps only around an edit. The minified file now
highlights at 0.8 s and 256 MB (was 31 s and 1.9 GB); `keystroke_long_line`
is 6.5 ms unwrapped and 2.4 ms wrapped (was 129 ms)
([benchmarks](../reports/benchmarks.md)). Checked by hand in the release
build; scrolling a capped row is slow in the debug build, where each x
lookup sorts the row's glyphs again. Typing latency on the minified file
was not measured.

### 8. Remaining measurements

On the fixed build: the other editors (memory and open time on the large
files, startup), scrolling and find in the large files, file-picker queries
and Git status on the kernel, and the long session. Re-measure memory and
the minified file. Profile with samply as in the report (launch Knot
directly, not through `env`); the file index is in `src/app/file_index.rs`,
Git under `knot-ext-vcs`.

Measured ([report](../reports/performance.md#next-to-the-other-editors)):
open time, highlighting, and memory for the three large files in all four
editors, the small file and startup in Knot and Zed, with `just perf-open`
(`scripts/perf-open.swift`), and the kernel's file index (`file index
scanned` milestone). The rest moved to [D265](../roadmap.md) when the session
was cut short. New: the minified file highlights at 3.3 s and 630–790 MB with
the display on (checkpoint 7's 0.8 s and 256 MB were measured with it
asleep).

Review gate: decide which findings become further checkpoints and which go
to the roadmap (the minified file, startup admission and the title bar
shift, search against rg, and the double read are ranked there).
