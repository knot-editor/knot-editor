# D253 — Leaner text search memory

Source: [roadmap D253](../roadmap.md). Background:
[workspace text search decision](../decisions/documents-and-persistence.md#workspace-text-search)
and [architecture](../architecture/documents-and-persistence.md#workspace-text-search).

## Outcome

On the kernel checkout (`~/src/linux`, 97k files, release build, Apple
Silicon), a text search with no matches peaks under 40 MiB and a search
capped at 100k lines under 60 MiB, measured as the peak memory footprint of
`/usr/bin/time -l`. Walking and searching overlap, so a search over a folder
the file index does not cover also gets faster.

## What is known

Baseline with today's `grep_bench`, which passes no limit and lists files by
walking the disk:

| Case | Peak footprint |
|---|---|
| walk only (empty pattern) | 33 MiB |
| `-F -w xyzzy_nomatch`, 0 lines | 100 MiB |
| `-F mutex_lock`, 25k lines | 118 MiB |
| `-F -i static`, 942k lines | 335 MiB |
| `rg -i -F static --json` | 11 MiB |

- The walk keeps a `ResourceEntry` per file (full URI and name, about 250 B).
  `search_text_in` then copies the URIs into a filtered and partitioned
  `Vec`, the local `visit_files` copies them again while normalizing, and
  `segments()` allocates per file. Together that accounts for most of the
  67 MiB between "walk only" and "0 lines".
- The product caps a search at 1,000 lines by default and 100k at most, and
  takes a workspace root's files from the file index
  (`FileIndex::walk` → `collect_files`, which also builds full URIs), not
  from the walk.
- A matching line costs about 250 B. This plan leaves that alone.

## Design

- **Files travel in directory batches.** A batch is one directory's URI and
  the names of its files to search. Providers build a file's URI only while
  reading it; results build one only for a file that matched. The file
  filter and the unsaved-text lookup run per batch, against the directory's
  relative path joined with each name.
- **`visit_files` consumes a stream of batches** instead of a `Vec` of URIs.
  The default implementation keeps reading a few files at a time; the local
  provider's rayon workers pull the stream themselves, so batches are
  consumed only as files are read, and a bounded channel feeding the stream
  keeps its producer from running ahead.
- **The visitor reads each file as a stream.** It gets a reader rather than
  the file's bytes, and the searcher reads through its reused per-thread
  buffer, so no whole file is held in memory.
- **The walk produces batches as it goes.** `files::walk` gains a form that
  hands each visited directory's files to a callback. `walk` collects
  through it, and text search sends them straight to `visit_files`, so the
  walk and the reads overlap. Reaching the limit or cancelling stops the
  walk as well.
- **The index produces the same batches** from its tree, with no I/O. It
  collects them up front: names only, plus one URI per directory.
- Result shape, ordering, and the limit's semantics stay unchanged.

## Exclusions

- Storing matching lines more compactly. A real gain needs a protocol
  change, which isn't worth it for the 100k-line case alone. It gets added
  as a checkpoint only if that case misses its target.
- Streaming partial results to JavaScript.
- The other walk consumers (`files::offer`) keep collecting.

## Deferred decisions

- None.

## Checkpoints

### 1. Realistic bench and baseline ✅

`grep_bench` takes `--limit <n>` (default 100,000) and `--index`. Baselines
under `--limit 100000` (peak footprint, MiB; list and search seconds):

| Case | Walk | Index |
|---|---|---|
| list only (empty pattern) | 31 (0.26 s) | 47 (0.29 s) |
| `-F -w xyzzy_nomatch`, 0 lines | 111 (0.30 + 1.00 s) | 82 (0.26 + 0.98 s) |
| `-F mutex_lock`, 25k lines | 113 (0.28 + 0.98 s) | 86 (0.30 + 0.99 s) |
| `-F -i static`, 100k lines (capped) | 84 (0.29 + 0.27 s) | 63 (0.30 + 0.30 s) |

The index figures include the index tree itself, which the product keeps
resident anyway.

Bench command (used by later gates), under `/usr/bin/time -l`, with and
without `--index`:
`cargo run --release -p knot-model --example grep_bench -- ~/src/linux mutex_lock -F --index`

### 2. Stream of file batches into `visit_files` 🚧

Peaks (median of 5 runs, MiB; list and search seconds of one run). Single
runs of the same binary vary by up to 70 MiB, so compare medians:

| Case | Walk | Index |
|---|---|---|
| list only (empty pattern) | 35 (0.35 s) | 27 (0.28 s) |
| `-F -w xyzzy_nomatch`, 0 lines | 36 (0.29 + 1.18 s) | 29 (0.27 + 0.96 s) |
| `-F mutex_lock`, 25k lines | 42 (0.32 + 0.95 s) | 35 (0.29 + 0.94 s) |
| `-F -i static`, 100k lines (capped) | 57 (0.33 + 0.22 s) | 51 (0.30 + 0.32 s) |

Scope decision: the visitor takes a reader instead of the file's bytes. With
whole-file reads, the rayon workers pulling neighbouring files at once read
the kernel's runs of 5–20 MB headers together and peaked at 220–240 MiB;
streaming reads remove that, and the index path already meets the outcome's
targets.

Deliverables: a `FileBatch` type (directory URI and file names), and
`FileSystemProvider::visit_files` taking a stream of batches, in both the
default implementation and `LocalFileSystemProvider`. The visitor still
receives the file's URI. `search_text_in` takes batches: it applies the
filter and the unsaved lookup per batch and computes `path` only for files
that matched. A `FileIndex` method returns the batches below a directory.
The disk path still walks first and splits the entries into batches. The
handler uses the index batches. Update the
[architecture](../architecture/documents-and-persistence.md#workspace-text-search)
text.

Validation: the existing `text_search` tests and the provider's
`visit_files_reads_each_file_until_the_visitor_stops` test, adapted. A test
that index batches and walk batches name the same files. The product test in
`src/app/product/tests/files.rs` still passes. Measure both bench modes.

Review gate: the bench commands from checkpoint 1; peaks recorded here.

**Implementation context:** `crates/knot-model/src/filesystem/mod.rs`
(`FileVisitor`, `visit_files` default, `VISIT_CONCURRENCY`),
`crates/knot-model/src/filesystem/local.rs` (`visit_files`: normalize the
directory once, join names; rayon `par_bridge` over a bounded channel),
`crates/knot-model/src/files/text_search.rs` (`search_text_in`, `Job::visit`,
`admits`), `crates/knot-model/src/files/index.rs` (next to `walk` and
`collect_files`), and `src/app/extensions/host/handlers.rs`
(`search_text_in_directories`).

**Model:** Opus. Changes a provider contract across threads, with early stop
and backpressure.

### 3. Walk and search in one pass

Deliverables: `files::walk` built on a per-directory callback form. Text
search over an unindexed directory runs that walk concurrently with
`visit_files`, sending each directory's batch as it is classified, and the
walk stops once the visitor stops or the search is cancelled. Record the
final numbers in the
[decision](../decisions/documents-and-persistence.md#workspace-text-search)
(replacing the D253 sentence) and in the architecture text, then delete this
plan and the roadmap item.

Validation: the walk's equivalence and index tests still agree with `walk`.
A test that a capped or cancelled search stops walking (a memory provider
with many directories, counting enumerations). Timing and memory for both
bench modes against the targets.

Review gate: the bench commands from checkpoint 1, plus a timing comparison
with `hyperfine` against `rg --json` on one pattern.

**Implementation context:** `crates/knot-model/src/files.rs` (`walk`: the
`FuturesUnordered` loop already yields `visited.files` per directory),
`crates/knot-model/src/files/equivalence.rs`, and `text_search.rs`
(`search_text` and the handler's unindexed branch join the walk future with
`visit_files` over a bounded channel).

**Model:** Opus. Concurrent producer and consumer, with stop and
cancellation propagating both ways.
