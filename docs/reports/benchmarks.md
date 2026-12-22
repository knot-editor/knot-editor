# Benchmarks

The baseline of the Criterion suite in `crates/knot-core/benches`,
`crates/knot-model/benches`, and `benches`. Numbers are the Criterion estimate (middle of
its interval) on an Apple M1 Pro, macOS 27.2, release profile, measured
2026-12-03. Other machines differ; compare runs on one machine.

Reproduce with `cargo bench -p knot-core -p knot-model`. To compare a change:
`cargo bench -p knot-core -p knot-model -- --save-baseline before`, apply the change, then
`cargo bench -p knot-core -p knot-model -- --baseline before` (a benchmark the baseline lacks stops the
run; run it on its own). Baselines stay local. Update this file on
deliberate re-runs and when a benchmark is added or changes shape.

Fixtures are generated: a 50,000-line Rust document (6,250 copies of an
eight-line unit) and the same repeated eight times, past the windowed-syntax
threshold, a 2,000-section Markdown document with Rust fences, and a
tree of 5,000 Rust files of 200 lines in 100 directories.

## Keystroke latency (`keystroke`)

Model work on `EditorState` and `BufferModel` with the caret mid-file, timed
until the syntax tree is current. No gpui, painting, or input delivery; a gap
between this and how typing feels is in
[performance](performance.md#where-knots-typing-time-goes).

| Benchmark | Time |
|---|---|
| `type_char_settled` | 3.1 ms |
| `insert_newline_settled` | 3.1 ms |
| `keystroke_long_line/type_char_unwrapped` | 6.5 ms |
| `keystroke_long_line/type_char_wrapped` | 2.4 ms (120 columns) |

Enter leaves the caret at column 0 and the indent query moves it to column 4
only once the background parse lands, so the indent is not foreground work.
The long-line benchmarks type in the middle of one 5 MB line of Rust, with the
editor laid out and reporting what it shows, as in a minified file.

## Syntax stages (`stages`)

| Benchmark | Time |
|---|---|
| `syntax_50k_rust/full_parse` | 85 ms |
| `syntax_50k_rust/incremental_reparse` | 6.0 ms (two edits: type and delete) |
| `syntax_50k_rust/indent_line` | 8 µs |
| `syntax_50k_rust/highlights_visible_window` | 80 µs (60 lines) |
| `syntax_50k_rust/highlights_after_top_level_error` | 80 µs (60 lines, after a stray `a` before the first `fn`) |
| `syntax_50k_rust/fold_starts_after_top_level_error` | 41 µs (the same) |
| `syntax_50k_rust/fold_regions` | 37 ms (includes an edit and its reparse, about 3 ms) |
| `syntax_50k_rust/symbols` | 36 ms (the same; 6,250 functions, computed once per revision) |
| `syntax_windowed_rust/rewindow` | 40 ms (two windows of about 140 KB, far apart) |
| `syntax_markdown/full_parse_with_injections` | 135 ms |

## Buffer and find

| Benchmark | Time |
|---|---|
| `buffer_50k/insert_delete_char` | 0.48 µs |
| `buffer_50k/snapshot_edited` | 62 ns |
| `find_50k_rust/literal_all` | 0.55 ms |
| `find_50k_rust/regex_all` | 2.2 ms |

## Files (`files`)

| Benchmark | Time |
|---|---|
| `files_5k/walk` | 5.4 ms |
| `files_5k/index_query` | 0.40 ms |
| `files_5k/text_search` | 55 ms |

Walk and search run against the warm file cache. For timing a real directory
or comparing with `rg`, use the `walk_bench` and `grep_bench` examples of `knot-model`.

## Extension trees (`tree`)

A tree of 50,000 loaded rows in a test window, measured 2026-12-23. Run it with
`cargo bench -p knot --features test-support --bench tree`.

| Benchmark | Time |
|---|---|
| `tree_50k/draw` | 0.33 ms (24.8 ms when every draw flattens and measures all rows) |
| `tree_50k/move_selection` | 0.80 ms (Down and two draws; 69 ms likewise) |

## Global allocator

mimalloc against the system allocator on this suite (macOS, 2026-12-03): no
measurable gain. Most benchmarks moved by less than 5% in either direction,
which is run-to-run noise; `type_char_settled` was about 7% slower and
`snapshot_edited` about 21% faster (51 ns). Parsing, highlighting, indent, and
folds were unchanged. Knot keeps the system allocator. The case for mimalloc
is glibc fragmentation on Linux, which has not been measured
([D257](../roadmap.md)).
