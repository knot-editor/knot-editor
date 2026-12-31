# Test suite speed

What the suite costs and what was already looked at, so nobody re-investigates
the same ground. Measure with `scripts/test-timings.py` (per-test, per-binary,
and per-module totals; per-test numbers come from a parallel run, so compare
runs on the same machine).

## Totals

Debug build, summed test time per binary and module. Differences in areas a
change didn't touch are run-to-run noise (about 10%).

| | Baseline (2026-11-27) | After proptest | After settings store |
|---|---|---|---|
| Tests | 2345 | 2341 | 2341 |
| Test run (wall) | 19.0s | 17.1s | 16.9s |
| Summed test time | 184.9s | 161.1s | 171.9s |
| `knot` | 76.1s | 71.0s | 63.9s |
| `knot` `app::product::tests` | 55.5s | 51.2s | 42.7s |
| `knot-ext-vcs` | 35.6s | 32.4s | 45.6s |
| `knot-ext-vim` | 20.6s | 18.4s | 21.3s |
| `knot-ext-workbench` | 15.8s | 14.2s | 11.7s |
| `knot-model` | 16.3s | 16.9s | 17.3s |
| `knot-core` | 13.8s | 2.3s | 2.9s |
| `knot-core` `buffer::differential_tests` | 10.8s | 0.7s | 0.7s |

The last column overlapped a build, so the `knot-ext-*` rows and the summed
total are inflated by contention; only the `knot` rows are comparable.

Baseline distribution: 1530 tests under 50ms, 628 at 50–200ms, 174 at
0.2–1s, 13 at 1s or more; the slowest was 2.2s.

## Findings

- **Differential buffer tests were oracle-bound, not optimization-bound.**
  `opt-level = 3` for `knot-core` in dev changed nothing: every step reread the
  whole text and rescanned every piece. They are now proptest properties
  (chunks are 256 bytes under `cfg(test)` so sealing needs few steps), which
  took 10.8s to 0.7s and shrinks failures. The anchored-range oracle and the
  `knot-model` generated file trees are properties too. The only seeded
  generator left is the ignored `snapshot_cost` measurement.
- **Product test setup.** `app::settings` rebuilt the whole native store on
  every read when no `ApplicationSettings` global was installed; it is now
  built once. What remains per test is about 27ms of process start (nextest
  runs one process per test) plus V8 isolate and extension-module setup.
- **`knot-ext-vcs`.** Serially (`-j1`) the 93 tests take 23s, 0.25s on
  average. Git is not the cost (`git init` is about 12ms). The floor is
  product launch (V8 isolates plus loading `@knot/vcs` and `@knot/git`), about
  0.15s per test. Of the 18.9s in-process run, 12.7s is waiting: 4.5s is
  startup, and most of the rest is 180–260ms waits in `git.rs` for the real
  file watcher and follow-up diff after an outside `git` change. That is
  product latency; shortening it would mean faking the watcher and losing what
  the tests check.
- **`knot-ext-vim`.** Serially the 71 tests take 10.7s; `vim::topics` is 5.6s
  of that (each topic runs its cases in one product, so launch is paid once).
- **`knot-ext-workbench`.** Serially the 84 tests take 8.9s; the slowest is
  0.54s (it waits on the real file watcher).
- The 35–45s per area in the parallel timings is contention, not cost.
- **A V8 code cache for extension modules is not worth it.** Parse and
  compile are 8.0ms per test against the 49ms launch floor (16%); a perfect
  cache would save about 2% of the serial vcs run, for a producer harness,
  binary size, and arch-specific silent misses.
- **No CI timing guard or budget.**

## Test hygiene found along the way

- gpui's `add_window_view` leaks the whole application, so every product test
  left its extension pool, watchers, and terminals running; under `cargo test`
  the process reached 1,400 threads and 1 GB, and terminal `fork`s stalled
  other tests on the malloc fork lock. Prefer `add_window` plus
  `VisualTestContext::from_window` wherever a test builds a whole application
  (`product_window` does, and `window_view` for a single view;
  `scripts/check-test-calls.sh` rejects `add_window_view`). The `knot` lib under `cargo test` went from 23s to 3s.
- Product-test races are usually a missing wait, not a product bug: asserting
  right after `run_until_parked` does not wait for a command the host runs, a
  gesture can run before the package registered its command or while an
  earlier gesture still moves focus, and polling with only the simulated clock
  can end before a real watch event arrives.
