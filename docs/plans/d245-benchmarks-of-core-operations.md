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
- Two scenarios:
  - **Type a character**: one ordinary character insertion through the
    editor's edit path — buffer commit, `SyntaxState` edit and
    foreground reparse attempt under the syntax budget, selection and
    caret settling.
  - **Insert newline**: `EditorState::insert_newline`, including
    `apply_pending_indent` — the indent query running on the reparsed
    tree to position the caret on the new line.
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
pending indent waits for the background parse. If the large Rust file
hits that path, the newline bench reports the foreground-only latency
and the plan's review gate records that the indent correction is
deferred — it does not silently present a partial number as the full
newline latency.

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

### 1. Headline keystroke latency

The typing and newline benchmarks above, plus the Criterion wiring and
the `just bench` recipe.

**Implementation context**: bench target under
`crates/knot-model/benches/`, driven through `EditorState` (edit entry
points in `crates/knot-model/src/editor/editing.rs`,
`insert_newline` and `apply_pending_indent` in
`crates/knot-model/src/editor/indentation.rs`) over a `BufferModel`
whose commit path feeds `SyntaxState::parse_in_foreground`
(`crates/knot-model/src/buffer.rs`, `crates/knot-model/src/syntax.rs`).
Fixture generation mirrors `crates/knot-model/src/large_documents.rs`
scaled to 50,000 lines. Add `criterion` as a dev-dependency of
`knot-model` with `harness = false` on the bench target.

**Validation**: `just bench` runs and reports both scenarios;
Criterion's test mode passes under `cargo nextest` or an equivalent
smoke invocation wired into `just check`.

**Review gate**: read the two headline numbers against the 1 ms
foreground budget and a 60 Hz frame. Record in this plan whether the
newline path's indent ran in the foreground or was deferred. Decide
then whether any number is bad enough to fix before checkpoint 2 or
only to record.

### 2. Stage and operation benchmarks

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
