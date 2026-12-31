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

### 1. ✅ Root dependencies

The root crate depends only on what it uses: `tempfile` and `jsonc-parser` come
with `test-support`, and `libc` is limited to Unix. Not compiled for Windows
locally.

### 2. ✅ Fixture operations, and the runtime tests move

The runtime tests run in `knot-host`, by topic under `engine/tests/`, against
the fixtures in `engine/tests/operations.rs`. A fixture takes every argument the
facade sends, because the host rejects an unknown one. `knot` no longer depends
on `v8`.

### 3. ✅ The provider and command tests move

All engine tests run in `knot-host`. The host tests one fixture error code; the
real codes stay covered in `knot` by `declaration_codes_match_public_typescript`.

### 4. ✅ `knot` stops using the host's test hooks

No manifest enables `knot-host/test-support`. The pool's `activity`,
`wait_for_turn`, and `is_released` are ordinary API, and the tests in `knot`
load an empty package through `load_package`. An extension can be loaded again
only once `is_released` holds, since its entry turn may still be running.

### 5. 🚧 The host loses its `test-support` feature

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

**Review gate:** `just check`; `rg test-support crates/knot-host` finds only the
`knot-protocol` dev-dependency, which belongs to [D323](../roadmap.md).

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
