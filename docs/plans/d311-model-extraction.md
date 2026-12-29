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

### 1. Extension record storage ✅
Done: see [extension record storage](../architecture/extension-host.md#extension-record-storage).

### 2. Recovery store ✅
Done: see [durable unsaved-document recovery](../architecture/documents-and-persistence.md#durable-unsaved-document-recovery).

### 3. Recovery restore decisions ✅
Done: see [durable unsaved-document recovery](../architecture/documents-and-persistence.md#durable-unsaved-document-recovery).

### 4. Window layouts ✅
Done: see [window layouts](../architecture/workbench-and-lifecycle.md#window-layouts).

### 5. Picker list ✅
Done: see [semantic UI](../architecture/semantic-ui.md).

### 6. Picker session ✅
Done: see [semantic UI](../architecture/semantic-ui.md).

### 7. Tree loading and rows ✅
Done: see [extension trees](../architecture/semantic-ui.md#extension-trees). `TreeState` also holds the inline edit's target and message.

### 8. Tree keyboard and actions 🚧
- Move speed search, arrow navigation, action focus, running rows, and activation.
- **Implementation context:** `key_down`, `search_key`, `refresh_search`, `activate`, `wait_for_more`, `select_edge`, and `invoke_action` in `tree_view.rs`. `Keystroke` is already a model type.
- **Review gate:** in the explorer, type to search, move between matches, and run a row action from the keyboard.
- **Model:** Sonnet. Builds on checkpoint 7's effects.

### 9. Tree inline editing
- Move the edit's answered text and commit or dismiss decision. The input entity, blur subscription, and channels stay.
- Close the item: update `architecture.md` and `semantic-ui.md`, remove D311 from the roadmap, and delete the plan.
- **Implementation context:** `src/app/tree_view/edit.rs`: `edit_commit`, `set_edit_feedback`, `drop_orphaned_edit`.
- **Review gate:** rename a file and create one in the explorer; a name already taken shows its message and blocks Enter.
- **Model:** Sonnet. Small and well tested.
