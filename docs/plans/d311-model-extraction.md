# D311: Move persistence and view state machines into knot-model

Status: 🚧 in progress. Executes [D311](../roadmap.md).

## Outcome

No user-visible change. Recovery, extension record storage, window-layout planning, and the picker and tree state machines live in `knot-model` with plain `#[test]`s. Root `knot` needs `rusqlite` only as a dev-dependency.

## Design

- **Persistence:** follow `state_database.rs` and its wrapper `src/app/record_store.rs`. The model does the SQLite work and decides delays; the shell spawns, waits on timers, and passes `now`. No spawn trait ([crate boundaries](../decisions/platform.md#crate-boundaries)).
- **View state:** the model owns state and transitions. Its methods return effects as data (request, selection change, invoke, scroll). The gpui entity applies them: emits events, scrolls, focuses, notifies.
- **Tests:** port logic tests to plain tests and delete the gpui versions. Keep gpui tests for wiring only: events, focus, scrolling, painting, drag, timers.
- **Excluded:** `product.rs` (glue over entities), `view_layout.rs` (entity composition; its focus stops are already in the model), tree drag and drop (pointer and timers), and all painting.
- **Deferred decisions:** none.

Every checkpoint ends with `just check`, and updates the docs that link a moved file.

## Checkpoints

### 1. Extension record storage 🚧
- Move `StorageOwner`, `StorageError`, the schema, connections, admission, and shutdown draining. The shell keeps a wrapper that spawns.
- Admission stays synchronous at the call. Draining stays an executor-free future, since blocking would deadlock gpui's single-threaded test dispatcher. The shell detaches it so connections close even if the waiter is dropped.
- **Implementation context:** `src/app/extensions/storage.rs` → `crates/knot-model/src/extensions/storage.rs`. Callers: `extensions/host.rs`, `host/handlers.rs`, `product/driver/application.rs`. The process test names itself by module path in `--exact`; update it. Fix the links in `extension-host.md` and `package-manager.md`.
- **Review gate:** remembered projects and bookmarks survive a restart.
- **Model:** Sonnet. A close precedent exists.

### 2. Recovery store
- Move snapshot types, schema, queries, debounce and coalescing, retry after failure, and flush. Scheduling a capture returns a write with a delay, like `DebouncedWrite`.
- Test coalescing and retry by passing instants, without a fake clock. Keep one gpui test that a capture is written after its delay.
- **Implementation context:** `src/app/recovery.rs` lines 56–829 and `recovery/tests.rs` → `crates/knot-model/src/recovery.rs`. `RecoveryService`, its globals, and `ApplicationRecovery` stay. Move `rusqlite` to root's dev-dependencies. Fix the link in `documents-and-persistence.md`.
- **Review gate:** type in an untitled document, wait two seconds, `kill -9` Knot, relaunch: the text is back.
- **Model:** Opus. It protects unsaved text, and the token and retry rules are subtle.

### 3. Recovery restore decisions
- Move the choices made while restoring: baseline, document state, and `RestoredResource`; already open, preserved, or restored; which snapshots startup restores; and which are listed as recoverable.
- **Implementation context:** `commit_restore`, `stage_snapshot`, `restore_at_startup`, `recoverable`, and `capture` in `src/app/recovery.rs`. `DocumentState` and `load_resource_kind` are already in the model. The shell still creates buffers and documents.
- **Review gate:** repeat checkpoint 2's check with a saved file changed on disk before relaunch; saving reports the conflict.
- **Model:** Opus. Small, but a wrong branch loses text.

### 4. Window layouts
- Move the layout types, decode, plan, and `fit_to_displays` with their tests. Capture walks the model `Workbench` and asks a closure for each tab's record, so document, editor, and terminal lookups stay in the shell.
- Add plain tests for capture: unrecorded tabs leave no gap in the selection, and focus counts container panes.
- **Implementation context:** `src/app/window_layout.rs` → `crates/knot-model/src/window_layout.rs`. Callers: `window_record.rs`, and `launch`, `sessions`, `reopen`, and `view_state` under `product/`.
- **Review gate:** quit with splits, a pinned tab, and a terminal; relaunch restores them.
- **Model:** Sonnet. Mostly a move; only capture changes shape.

### 5. Picker list
- Move entries, sections, tabs, matching, displayed lines, and selection into a `PickerList`. Completion styles come in as an argument.
- **Implementation context:** `src/app/picker.rs`: `PickerEntry`, `PickerSection`, `PickerTab`, `ListLine`, `filter`, `refilter`, `rebuild_lines`, `move_selection`. Mirror `popup_list.rs`. New `crates/knot-model/src/picker.rs`.
- **Review gate:** Search Everywhere filters, switches tabs, and wraps the selection.
- **Model:** Sonnet. Self-contained logic with good tests.

### 6. Picker session
- Move supplied answers, toggles, nested levels, row actions, the pending Enter, and key decisions. The model holds the query; an effect tells the view to replace the field's text or placeholder. `SavedRows` wraps a `PickerList`.
- **Implementation context:** `supply`, `ask`, `asks`, `set_aside`, `restore`, `open_level`, `answer_open`, `confirm`, and `key_down` in `src/app/picker.rs`. `PickerEvent` stays the entity's outward contract, so `product.rs` does not change.
- **Review gate:** in Search Everywhere, open a row's actions with →, go back with ←, and press Enter before results arrive.
- **Model:** Opus. Ordering between query, answers, and levels is easy to break.

### 7. Tree loading and rows
- Move children, generations, paging, expansion, row flattening, selection, reveal, and provider ownership into a `TreeState`.
- **Implementation context:** `src/app/tree_view.rs` (`request_children`, `apply_response`, `advance_reveal`, `is_loaded`, `clear_provider`) and `Rows` in `tree_view/rows.rs` → `crates/knot-model/src/tree.rs` and `tree/rows.rs`. `sync_list` and scrolling stay. Keep the cached `Rc<Rows>`: rendering compares it by pointer. Until checkpoint 9, the inline edit is passed in as plain target and message.
- **Review gate:** the explorer expands, refreshes, and reveals the current file; the Git log loads more commits on scroll.
- **Model:** Opus. The largest state machine, with stale-answer rules.

### 8. Tree keyboard and actions
- Move speed search, arrow navigation, action focus, running rows, and activation.
- **Implementation context:** `key_down`, `search_key`, `refresh_search`, `activate`, `wait_for_more`, `select_edge`, and `invoke_action` in `tree_view.rs`. `Keystroke` is already a model type.
- **Review gate:** in the explorer, type to search, move between matches, and run a row action from the keyboard.
- **Model:** Sonnet. Builds on checkpoint 7's effects.

### 9. Tree inline editing
- Move the edit's target, validation message, answered text, and commit or dismiss decision. The input entity, blur subscription, and channels stay.
- Close the item: update `architecture.md` and `semantic-ui.md`, remove D311 from the roadmap, and delete the plan.
- **Implementation context:** `src/app/tree_view/edit.rs`: `edit_commit`, `set_edit_feedback`, `drop_orphaned_edit`.
- **Review gate:** rename a file and create one in the explorer; a name already taken shows its message and blocks Enter.
- **Model:** Sonnet. Small and well tested.
