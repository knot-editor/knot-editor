# Decouple `knot-host` from `knot`

Status: 🚧 in progress. Roadmap item [D320](../roadmap.md).

## Goal

`knot-host` tests its own engine, without `knot` or a `test-support` feature,
and its engine is private. The root crate depends only on what it uses. Nothing
changes for the user.

## Design

- **Fixture operations.** The engine tests in `knot` use about 27 real handlers,
  whose argument types live in `knot` and `knot-model`. In `knot-host` they use
  test-only `#[host_operation]`s with the same wire names and small local
  argument structs, as `readClipboardText` in `engine/tests.rs` already does.
  Moving the real declarations into `knot-protocol` was rejected: it is a huge
  change that drags model types down with it.
- **Drift.** Fixtures can differ from the real handlers. The generated
  `operations.d.ts` checks the facade against the real arguments, and the
  product tests in `knot` and `knot-ext-*` run the real handlers on V8.
- **Registry.** The linked `inventory` registry stays global. Injecting it would
  touch every pool constructor, and `inventory` would still fill it. The one
  operation the host itself requests, `mutateKeybindings`, is checked at startup
  instead of on the first key binding.
- **No behavior behind a feature.** What the product test driver needs from the
  pool (`activity`, `wait_for_turn`, `is_released`) is ordinary API. Everything
  else only tests use is `#[cfg(test)]` and adds no channel, lock, or branch to
  a production path.

## Exclusions

- The `test-support` features of `knot`, `knot-model`, `knot-core`, and
  `knot-protocol` ([D323](../roadmap.md)).
- Moving the Unix process helpers out of `src/app` ([D325](../roadmap.md)); this
  plan only limits `libc` to Unix.
- Typing the bridge and the two-pass `just operation-types`
  ([D319](../roadmap.md)).
- Fixing the engine bugs B008 to B010. The moved tests keep their assertions.

## Checkpoints

### 1. 🚧 Root dependencies

**Implementation context**
- Root `Cargo.toml`: remove `unicode-width` and `interprocess`; make `tempfile`
  and `jsonc-parser` optional, enabled by `test-support`, and add both to
  `[dev-dependencies]`, as `pollster` does; move `libc` under
  `[target.'cfg(unix)'.dependencies]`. Drop `unicode-width` from the workspace
  too if no crate uses it.
- `crates/knot-model/src/launch_socket.rs`: `pub use` the `Listener` that `bind`
  returns; `src/app/product/launch.rs` (`run`) names it from there.
- `src/app/terminal/process.rs`, `src/app/extensions/process.rs`, and
  `src/app/product/tests/processes.rs` use `libc`: check that each use is
  gated to Unix.

**Tests:** none new. `cargo tree -p knot -e normal --depth 1` lists none of the
removed or optional crates.

**Review gate:** `just check`, and `cargo check -p knot-app` for a build without
`test-support`.

**Model:** Sonnet; mechanical manifest edits.

### 2. Fixture operations, and the runtime tests move

Moves the tests of `src/app/extensions/host/engine_tests.rs` up to
`unload_settles_waiting_execution_and_rejects_stale_responses` and the shutdown
test after it, except the tree and completion provider ones: key bindings,
personal config, disposers, buffers, observation, requests, and responses.

**Implementation context**
- Turn `crates/knot-host/src/engine/tests.rs` into a parent of topic files under
  `engine/tests/`. It already has `key`, `package_graph`, and `config_graph`, so
  drop the copies.
- `engine/tests/operations.rs`: the fixtures these tests need, with context `()`
  and `knot-protocol` types, plus the helpers `operation`, `success`, and
  `keybindings_applied`. Reuse the name of each handler function so the test
  bodies change little. The existing `readClipboardText` fixture moves here.
- The only `v8` use in `knot` is
  `private_dispatch_handles_ignore_author_globals_and_teardown_rejects_new_requests`:
  once it moves, remove `v8` from the root `Cargo.toml`.

**Tests:** the moved ones pass with unchanged assertions. The number of tests
removed from `knot` equals the number added to `knot-host`.

**Review gate:** `just check`; `cargo nextest run -p knot-host`.

**Model:** Opus; the fixtures must keep what each test proves.

### 3. The provider and command tests move

Moves the rest, trees, completion providers, commands, cancellation, heap
exhaustion, and logged failures, then deletes `engine_tests.rs` and its `mod`
in `src/app/extensions/host.rs`.

**Implementation context**
- `engine/tests/operations.rs`: add the remaining fixtures. A contract's schema
  is a `serde_json::Value` and tree density is a string, replacing
  `knot_model::contracts::ContractSchema` and `TreeDensity`.
- `facade_maps_every_host_error_to_a_stable_javascript_name`: the facade treats
  every code alike, so test one fixture code, sent as an ordinary failed
  response rather than through `set_test_host_error`. The real codes stay
  covered in `knot` by `declaration_codes_match_public_typescript`.
- `failing_commands_tree_providers_and_provider_calls_are_logged_with_a_stack`:
  build a `tracing-subscriber` formatter in place of `crate::app::logging`. It
  installs a global subscriber, as another host test does; nextest runs each
  test in its own process.
- `heap_exhaustion_probe_runs_in_a_sacrificial_process` starts its child by test
  path: update the path.

**Tests:** as in checkpoint 2.

**Review gate:** `just check`; no `engine_tests` left in `src`.

**Model:** Opus; the same work as checkpoint 2, with subprocess and logging tests.

### 4. `knot` stops using the host's test hooks

**Implementation context**
- `crates/knot-host/src/scheduler.rs`, `engine/pool.rs`, `pool.rs`: compile
  `Activity`, `activity`, `wait_for_turn`, `is_released`, and the
  `finished_turns` and `turn_finished` state behind them unconditionally. The
  users are `src/app/product/driver/mod.rs` and `src/app/extensions/host/testing.rs`.
- `ProductExtensionHost::load` in `testing.rs` calls the test-only
  `ExtensionPool::load`: use `load_package` with an empty one-file module graph.
  Its callers are in `host/tests.rs`, `host/handlers.rs`, and
  `product/tests/sessions.rs`.
- `src/app/extensions/host/tests.rs`: build the pool with `PoolConfig::new` and
  an inert `TimerDriver` instead of `single_worker`, and assert through
  `activity` and the lifecycle events instead of `diagnostics`. Move an
  assertion about scheduler state alone to `scheduler/tests.rs`.
- Remove `knot-host/test-support` from the root `test-support` feature and the
  root dev-dependency on it.

**Tests:** the existing `knot` and `knot-ext-*` suites pass.

**Review gate:** `just check`; no `knot-host/test-support` in any manifest.

**Model:** Opus; the driver's waiting decides whether every product test is stable.

### 5. The host loses its `test-support` feature

**Implementation context**
- Delete the feature from `crates/knot-host/Cargo.toml`, and make each remaining
  `any(test, feature = "test-support")` gate `cfg(test)`. Delete wrappers of
  `ExtensionPool` that nothing uses any more.
- `scheduler.rs`: remove the `blocking` channel of `CompletionSlot` and
  `CompletionReceiver`. Tests wait on the oneshot, sharing one bounded wait with
  `recv_bounded` in `engine/execution.rs`.
- `engine/marshal.rs` (`host_request_callback`) and `RuntimeLocalState`: remove
  `host_error`, `configured_error`, and `set_test_host_error`.
- `TestGate` and the entered signal stay under `cfg(test)`: a test installs them
  explicitly and no production path checks them.

**Tests:** the host suite passes, including the scheduler tests that used
`recv_timeout` and `try_recv`.

**Review gate:** `just check`; `rg test-support crates/knot-host` finds nothing.

**Model:** Opus; completion delivery is concurrent code.

### 6. Private engine and startup check

**Implementation context**
- `crates/knot-host/src/lib.rs`: make `engine` private. `pool.rs` already
  re-exports most of what `knot` uses; add `RuntimeError` and
  `validate_module_graph_entry`, for `src/app/personal_config.rs` and
  `src/app/folder_config.rs`. Reduce what the compiler then reports as unused.
- `crates/knot-protocol/src/declarations.rs`: an `OperationRegistry` check that
  a named operation exists and takes a given argument type, next to
  `validate_context`.
- `crates/knot-host`: one function checks the operations the host requests, and
  owns the `mutateKeybindings` name that `flush_keybinding_mutations` in
  `engine/capsule.rs` uses. `install` in `src/app/extensions/host.rs` calls it
  beside `validate_context`.
- Docs: update the boundaries table in `docs/architecture/extension-host.md`,
  record fixture operations and the global registry under
  [handler declarations](../decisions/extension-host.md#handler-declarations),
  then remove this plan and the roadmap item.

**Tests:** in `declarations.rs`, the check rejects a missing operation and a
wrong argument type; in `knot`, the linked registry passes it.

**Review gate:** `just check`, then `just run`: a binding set in `post-init.js`
works.

**Model:** Sonnet; small and guided by the compiler.
