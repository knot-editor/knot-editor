# D294 — Streaming text search

Status: 🚧 approved, not started. Source: [roadmap D294](../roadmap.md).
Builds on [workspace text search](../architecture/documents-and-persistence.md#workspace-text-search).

## Outcome

The results tab and the Find in Files popup fill while the search runs, so a
rare match in a big tree shows as soon as it is found. Results always appear
in path order and only append, so nothing moves under the reader.

## Design

- **Path order.** Files are searched in parallel but emitted in order: a
  file's results wait until every file before it is done. Paths compare
  segment by segment. Once the lines found pass the limit, no new file starts
  and the started ones finish. Files start in path order, so a capped result
  is exactly the first lines in path order.
- **Directories outside the index** are walked fully and sorted before the
  search. This gives up overlapping walk and search there; workspace roots are
  indexed.
- **`files.searchText` returns an async iterable** of `{ files, more }`
  batches and no longer a promise. A search is finite and has one consumer
  that may leave early; listeners stay the form for open-ended events. It
  starts on the first read, and leaving the loop closes it. `more` is true
  only on the last batch, which may have no files.
- **Pacing.** The first results are delivered at once, later ones about every
  100 ms. Results queue up to the search's limit, so a slow reader gets larger
  batches and never blocks a search thread.
- **`group` stays.** Leaving a loop acts only between batches, so a new search
  needs the group to cancel one still waiting for a match. The waiting read
  rejects with `Cancelled`.
- **A picker's `onQuery` may return an async iterable** of answers, each
  replacing the one before. Knot asks for the next answer after applying one,
  and stops iterating when the query changes or the picker settles. Later
  answers to one query keep the highlighted row and the scroll position.
- **Results tab.** A changed search keeps the old results until its first
  batch. For the same search (Refresh, or opened from the popup), batches
  replace what is shown only once they hold more lines than it, or at the end.
  The bar shows "Searching…" with a running count. Line numbers are padded per
  file, so earlier lines never shift.

## Exclusions

- Iterables for process output, watches, and other listeners.
- Streaming `files.search`, completion lists, or a picker's `onOpen`.
- Stopping a dismissed popup's search while it waits for a match: it stops at
  its next batch or its end.

## Checkpoints

### 1. Model: ordered, incremental results

Deliverables:
- Index batches and sorted walk batches in tree order.
- The search hands files to a sink in path order as they become final, and
  returns whether more matched. The handler collects them, so the API is
  unchanged.

Validation:
- Model tests: order when files finish out of order; `a.txt` beside `a/`;
  unreadable, binary, and unsaved files not blocking later ones; an exact
  capped prefix; a cap and a cancel stopping early.

Review gate: `just check`, and `grep_bench` before and after on a large
checkout, comparing time and peak memory with the
[recorded numbers](../decisions/documents-and-persistence.md#workspace-text-search).

**Implementation context:**
- `crates/knot-model/src/files/text_search.rs`: `Job` gains the reorder
  buffer. `Collect` stops on a per-file cap instead of the shared count, so a
  started file is never cut short by later ones.
- `FileVisitor` and `visit_files` in `crates/knot-model/src/filesystem/mod.rs`
  and `local.rs`: number files as they are pulled and report unreadable ones
  too, so the order has no gaps. The default implementation uses `buffered`.
  Unsaved text replaces the contents in the visitor, not in the batch filter.
- `collect_batches` in `files/index.rs` emits a directory's files after its
  subdirectories; it must split them around each subdirectory.
  `walk_batches` in `files.rs` is unordered.
- Callers to update: `search_text_in_directories` in
  `src/app/extensions/host/handlers.rs`, `examples/grep_bench.rs`,
  `benches/files.rs`.

**Model:** Opus. A concurrent reorder buffer with limit and cancel invariants.

### 2. `files.searchText` as an async iterable

Deliverables:
- Native start, next, and close operations over a search owned by its
  extension lifecycle, with the pacing above.
- One JS helper that wraps such operations as an async iterable, the
  declarations, and the extension test host.
- `@knot/search` collects the batches, with no visible change.

Validation:
- Product tests: batches in order; `more`; errors on the first read; `break`
  and a thrown error closing the search; `group` cancelling a waiting read;
  unload ending a running search; no registry entry left behind.
- Existing `@knot/search` and test-host suites.

Review gate: `just check`.

**Implementation context:**
- Handler and arguments: `search_text` in
  `src/app/extensions/host/handlers.rs`; `begin_text_search` and
  `text_searches` in `src/app/extensions/host.rs`. Mirror the `Processes`
  registry (`src/app/extensions/process.rs`, `readProcessOutput` in
  `handlers/process.rs`), and release it in `remove_foreground_lifecycle`.
- Protocol: `TextSearchResult` in `crates/knot-protocol/src/lib.rs` and
  `declarations.rs`.
- JS: `searchText` in `crates/knot-host/src/js/bootstrap.ts`, and `knot.d.ts`.
- Test host: `searchText` and `holdTextSearch` in
  `scripts/extensions/testing/host.ts`. Add a way to release batches one at a
  time for checkpoints 3 and 5.
- Tests: `src/app/product/tests/files.rs`,
  `scripts/extensions/testing/files.test.ts`.

**Model:** Opus. A new API form with ownership and cancellation across the host.

### 3. The results tab fills as it searches

Deliverables:
- The results tab behavior above, including the caret kept while results grow.

Validation:
- Package tests: growing results; a changed search; a Refresh that never
  shrinks; a search replaced midway; a tab closed midway; an error after some
  batches; the highlighted match selected once its batch arrives, unless the
  caret moved.

Review gate: `just check`, then in Knot search a big tree for a rare and a
common word, change the query midway, and Refresh.

**Implementation context:**
- `extensions/@knot/search/src/resultsTab.ts` (`refresh`, `searchOnce`,
  `show`, `openResults`) and `results.ts` (`render`, `summary`).
- `setText` edits only what differs, so re-rendering grown results keeps the
  caret and scroll.
- Tests: `test/resultsTab.test.ts`, `test/results.test.ts`.

**Model:** Sonnet.

### 4. Picker answers as an async iterable

Deliverables:
- `onQuery` accepts an async iterable, in top-level and nested lists.
- Highlight and scroll kept across the answers to one query. An Enter waiting
  for rows confirms on the first answer with rows, or on the last answer.
- An answer that switches the tab ends its iteration.

Validation:
- Product tests: answers replace each other; highlight kept by row ID; a new
  query and settling both end the iteration and run the generator's `finally`;
  a stale answer dropped; a failure after a first answer; the waiting Enter.

Review gate: `just check`.

**Implementation context:**
- JS: `showPicker` and `pickerAnswer` in
  `crates/knot-host/src/js/bootstrap.ts`. The callback replies with one answer
  and whether more follow, and keeps the iterator for a `more` event.
- Native: `follow_surface` and `follow_picker` in
  `src/app/extensions/host/handlers.rs` ask for the next answer under the same
  generation; `PickerAnswer` in `crates/knot-protocol/src/lib.rs`.
- `Picker::supply` in `src/app/picker.rs` resets the highlight on every
  answer; `answered` already tells a later answer to the same ask.
- Test host `showPicker` in `scripts/extensions/testing/host.ts`; product
  tests in `src/app/product/tests/transient.rs`.

**Model:** Opus. Overlapping calls, stale answers, and settling interact.

### 5. The popup fills as it searches

Deliverables:
- Find in Files yields an answer per batch, with "Searching…" in the footer
  until the end and "No matches" only then. As today, the previous rows stay
  until the first answer.
- Opening a tab midway passes the lines listed so far as incomplete, so the
  tab searches on.
- Durable behavior and rationale moved into the docs; the plan and the roadmap
  item removed.

Validation:
- Package tests: growing rows, the footer, no matches, and opening a tab
  midway.

Review gate: `just check`, then in Knot search a big tree for a rare word,
press Enter on a partial list, and press Cmd+Enter midway.

**Implementation context:**
- `extensions/@knot/search/src/findInFiles.ts` (`onQuery`, `listed`) and
  `answerFor` in `rows.ts`; tests in `test/extension.test.ts`.
- Docs: `docs/architecture/documents-and-persistence.md`,
  `docs/architecture/semantic-ui.md`, their decision files and index lines,
  and `docs/extension-api/`.

**Model:** Sonnet.
