# B008: Extension isolate races and leaked promises

Roadmap item: [B008](../roadmap.md). References:
[report](../reports/architecture-review.md#state-machine-bugs-and-foreground-blocking),
[teardown](../architecture/extension-host.md#disposal-cancellation-and-teardown).

## Outcome

Dropping a provider call or failing a keybinding batch affects only the
invocation concerned: the extension keeps running, and its other promises
settle.

## Bugs

1. `reject_pending_for_root` removes entries whose response is already queued,
   so that response's turn is fatal.
2. Dropping a provider call while its keybinding batch is in flight removes the
   batch's own entry. The batch's reply is refused, `keybinding_batch_pending`
   stays set, and every later response is deferred forever.
3. Batch failure discards deferred responses, so unrelated promises never
   settle. It also skips `settle_turn`, so invocations that finished while the
   batch was pending wait for another turn.
4. `cancel_provider_turn` skips `settle_turn`, so rejections from async abort
   listeners are lost or blamed on a later turn. Synchronous throws are already
   caught.

## Design

- **One rejection helper.** `reject_pending_for_root` and
  `reject_pending_for_command` share one body, parameterized by which entries
  match. It takes the resolver but keeps the entry when `response_queued` is
  set or the entry has no resolver (the batch); it removes the others.
- **Batch failure** fails its invocation as today, rejects that invocation's
  outstanding requests with `Cancelled`, then continues into the existing path
  that settles deferred responses and ends in `settle_turn`.
- **Provider cancellation** ends in `settle_turn`.
- Both remove an execution before `settle_turn` runs, so they add its root to
  the outcome's `settled`, and drop the unhandled-rejection report of its own
  promise: a cancelled invocation must not log `Cancelled`.

## Exclusions

Bindings that other invocations queue while a failing batch is in flight are
still dropped: it takes an invalid binding and a few milliseconds' overlap.

## Checkpoint 1: fix and test 🚧

**Deliverables:** the design above, one commit per bug where they separate
cleanly, and the sentence on queued responses in `extension-host.md` widened
from commands to provider calls.

**Implementation context:**

- All code changes are in `crates/knot-host/src/engine/capsule.rs`:
  `cancel_provider_turn`, `resume_response_turn`, `reject_pending_for_root`,
  `reject_pending_for_command`. `RejectionReport` holds the promise to compare
  with `ActiveExecution::promise`.
- `RuntimePool::respond` in `engine/pool.rs` sets `response_queued`; it needs no
  change.
- Tests go in `engine/tests/`. Mirror
  `command_cancellation_consumes_an_already_queued_response_without_ending_the_lifecycle`
  (`cancellation.rs`, with `block_the_worker` to order the race),
  `a_dropped_completion_call_aborts_its_signal` (`providers.rs`), and
  `keybinding_batch_settles_before_await_continuation_and_rejects_turn_errors`
  (`keybindings.rs`).

**Tests**, each failing before its fix:

1. A provider call dropped with its response already queued leaves the
   extension running.
2. A provider call dropped during its keybinding batch: after the batch's
   reply, another invocation's request still settles.
3. A failed batch settles another invocation's deferred response, and rejects
   the failed invocation's own request with `Cancelled`.
4. An async abort listener's rejection is logged on the cancelling turn, and
   the cancelled call itself logs nothing.

**Review gate:** `cargo test -p knot-host` and `just check` pass. There is
nothing to try by hand: the races need controlled timing.

**Model:** Sonnet; a small change in one file, with seams and tests named.
