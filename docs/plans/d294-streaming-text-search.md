# D294 — Streaming text search

Status: 🚧 in progress. Source: [roadmap D294](../roadmap.md).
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

### 1. ✅ Model: ordered, incremental results

`search_text_in` and `search_text` hand each file to a sink in path order and
return whether more lines matched; the `files.searchText` handler collects them.
See [workspace text search](../architecture/documents-and-persistence.md#workspace-text-search)
and its [measurements](../decisions/documents-and-persistence.md#workspace-text-search).

### 2. ✅ `files.searchText` as an async iterable

`readItems` in `crates/knot-host/src/js/bootstrap.ts` wraps start, next, and
close operations as an async iterable; `searchAll` in `@knot/search` collects
the batches for the popup until checkpoint 5 streams them. In package tests,
`releaseBatch` of a `holdTextSearch` yields one file per batch, then the end.
See [workspace text search](../architecture/documents-and-persistence.md#workspace-text-search).

### 3. ✅ The results tab fills as it searches

`refresh` in `extensions/@knot/search/src/resultsTab.ts` shows each batch as it
arrives. During a Refresh the bar counts what the new search has found, which
can be fewer lines than are still listed. A search that fails midway keeps what
it found. Closing the tab stops its search at the next batch or its end.

### 4. ✅ Picker answers as an async iterable

`showPicker` in `crates/knot-host/src/js/bootstrap.ts` keeps the iterator and
`follow_picker` asks for each next answer. In package tests, the test host
reads an iterable to its end before the next query or the scripted answer, so
settling midway needs support there. See
[extension transient interactions](../architecture/semantic-ui.md#extension-transient-interactions).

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
