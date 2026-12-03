# D245 — Benchmarks of core operations

Source: [D245](../roadmap.md#architecture-and-technical-debt). Related:
[syntax highlighting decision](../decisions/semantic-ui.md#syntax-highlighting)
(the 1 ms foreground budget these benchmarks guard),
[workspace text search](../decisions/documents-and-persistence.md#workspace-text-search),
[workspace file index](../decisions/documents-and-persistence.md#workspace-file-index).

## Outcome

A Criterion benchmark suite whose headline number is the latency a user
feels: typing in a 50,000-line Rust file. Supporting low-level benchmarks
cover the stages that latency is made of, so a regression in the headline
number can be localized. `just bench` runs the suite; benchmarks are not
gated in CI.

## Headline measurement

Model-level keystroke latency, measured on `EditorState` + `BufferModel`
in `knot-model` (no gpui, no painting, no OS input):

- Fixture: a Rust document of 50,000 lines, fully parsed before timing
  starts (setup — file load and the initial full parse — is outside the
  timed region).
- Caret in the middle of the file, so incremental work is not flattered
  by an edit at the start or end.
- Two scenarios, both in settled variants only:
  - **Type a character** (`type_char_settled`): one ordinary character
    insertion through the editor's edit path, timed together with the
    background parses it triggers until the tree is current.
  - **Insert newline** (`insert_newline_settled`):
    `EditorState::insert_newline` plus settling, ending when
    `apply_pending_indent` has run the indent query on the reparsed
    tree and positioned the caret on the new line.
- Report per-keystroke latency (typing is measured as a steady-state
  run of edits, not one cold edit), for both scenarios, so the numbers
  can be compared against the 1 ms foreground syntax budget and against
  a frame interval.

Scope boundary: this measures the model work an edit triggers, which is
the part of keystroke latency Knot's core owns. gpui layout, painting,
and platform input delivery are excluded; if the headline number is
healthy but typing still feels slow in the app, that gap is a finding
for D237, not something this suite hides by inflating its scope.

One behavior the bench must surface rather than average away: when the
foreground parse overruns its budget, the tree is not current and the
pending indent waits for the background parse. Foreground-only variants
were measured during development and dropped: they report a few
microseconds only because the parse and indent work is deferred out of
the timed region, which is not the latency a user perceives. The
settled newline benchmark therefore ends at the final caret position,
and its setup check prints the caret before and after settling so the
deferred path stays visible.

## Supporting benchmarks

Each maps to a stage of the headline path or a named expensive
operation. The deleted measurement tests (dropped in `426b34e1`) are
inspiration, not a checklist.

- `knot-core`: insert/delete edits on a large text buffer; snapshot
  creation over a large buffer.
- `knot-model` syntax stages: full parse of the large Rust document;
  incremental reparse after a one-character edit; Markdown parse with
  injections; indent query for one line; highlight query over a
  visible-range-sized window; fold regions.
- `knot-model` buffer and files: find-all in a large document; file
  walk over a generated directory tree; file-index query; workspace
  text search over the same tree.

## Design choices (agreed)

- **Harness: Criterion**, with locally saved baselines
  (`--save-baseline` / `--baseline`) for before/after comparison.
  Baselines are not committed.
- **Guarding: manual plus smoke.** `just bench` runs the full suite.
  `just check` only proves the benchmarks compile and run briefly
  (Criterion's test mode); no CI regression threshold — runner noise at
  the 1 ms scale would make it flaky.
- **Placement: per-crate `benches/`** in `knot-core` and `knot-model`,
  following Cargo convention. No new benchmark crate. Benchmarks run in
  release mode against the same public APIs the tests use.
- **Fixtures: generated, deterministic.** The 50k-line Rust document
  and the walk/search directory tree are built in benchmark setup from
  generators (the `large_documents` unit pattern scaled to 50,000
  lines), never committed as large files.
- The existing `walk_bench` / `grep_bench` examples and the
  `walk-bench` / `grep-bench` recipes stay; they answer different
  questions (ad hoc timing against a real directory, `rg` comparison
  with hyperfine).

## Exclusions

- Extension host and app-level latency: V8 isolate creation, bundled
  package memory, extension key handling, selection notification
  (the remaining deleted measurements). They need a gpui/V8 harness
  that does not fit Criterion; deferred until a change needs them.
- Startup, large-file opening as a user experiences it end to end, and
  rendering: D237's territory.
- Allocator comparison: D257 consumes this suite once it exists.

## Checkpoints

### 1. ✅ Headline keystroke latency

Done: `type_char_settled` and `insert_newline_settled` in
`crates/knot-model/benches/keystroke.rs`, run with `just bench` and
smoke-tested by `just bench-smoke` in `just check`. Settled latency on
the 50,000-line Rust file is about 3.5 ms per keystroke for both, well
inside a 60 Hz frame, dominated by the incremental reparse; the
newline indent is deferred to the background parse, not foreground
(the caret sits at column 0 after Enter and moves to column 4 on
settling). The review gate decided record-only: no optimization
before checkpoint 2. The numbers move to the persistent report at
close-out (checkpoint 3).

### 2. Stage and operation benchmarks (implemented; review gate pending)

The supporting set listed above, added per crate.

**Implementation context**: `crates/knot-core/benches/` over
`TextBuffer` and its snapshot (`crates/knot-core/src/buffer.rs`);
`crates/knot-model/benches/` over `SyntaxState`
(`parse_in_foreground`, `highlights`, `line_indent`, fold regions),
buffer find (`crates/knot-model/src/buffer/find.rs`), and
`files::walk`, the file index, and `search_text_in`
(`crates/knot-model/src/files/`), reusing the provider setup pattern
from `crates/knot-model/examples/walk_bench.rs` and
`grep_bench.rs`. The directory-tree fixture is generated once per
benchmark group in a temporary directory.

**Implemented**: `knot-core/benches/buffer.rs`, and
`knot-model/benches/stages.rs` and `files.rs`, with the Rust fixture
shared in `benches/common`. `just bench` runs both crates' benches
(the libraries set `bench = false` so smoke mode skips unit tests).
Measured on 2026-12-03: insert+delete char 0.5 µs, snapshot 63 ns; full
parse 85 ms, incremental reparse (two edits) 6.3 ms, indent line 8 µs,
highlights over 60 lines 82 µs, fold regions 38 ms (includes an edit and
its reparse), Markdown parse with injections 135 ms; find-all literal
0.56 ms, regex 2.2 ms; 5,000-file walk 5.7 ms, index query 0.4 ms, text
search 54 ms. The reparse dominates the headline 3.4 ms, as expected.

**Validation**: `just bench` runs the whole suite in a tolerable time
(minutes, not tens of minutes); smoke mode still passes in
`just check`.

**Review gate**: every supporting number is present and plausible
against its stage's share of the headline latency; drop or rescope
any benchmark that duplicates another's signal or makes the suite
slow enough that nobody runs it.

### 3. Close out

Record the baseline numbers, update the docs that own the budgets,
and remove D245.

**Persistent results**: the full results of every benchmark (headline
and supporting) live in a new `docs/reports/benchmarks.md`, not in
this plan: a table per benchmark with its number, the date and machine
it was measured on, and how to reproduce it (`just bench`, plus
`--save-baseline` / `--baseline` comparisons). It is a living baseline:
update it on deliberate re-runs and whenever a benchmark is added or
changes shape, so D257, D253, and syntax work read their before/after
from there. Unlike the other current report, it is not removed when
D245 completes, since later items consume it; adjust the
`docs/README.md` description of `reports/` in the same change if this
needs saying there.

**Implementation context**: note the measured foreground-parse costs
beside the 1 ms budget in
`docs/decisions/semantic-ui.md#syntax-highlighting` (only if the
measurements change what it claims — otherwise leave it), document
`just bench` in `docs/development.md`, remove the D245 item from
`docs/roadmap.md`, and delete this plan.

**Validation**: `just check` passes; `just bench` from a clean
checkout reproduces the recorded order of magnitude.

**Review gate**: the suite is the one future changes (D257, D253,
syntax work) will actually run — confirm the recipe and benchmark
names read that way.

## Deferred decisions

- Whether any benchmark graduates to a CI gate, once there is a
  history of stable numbers from one machine.
- Host/app-level latency benchmarks (see Exclusions), if a change
  ever needs them guarded.
