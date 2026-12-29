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

### 8. Tree keyboard and actions ✅
Done: see [extension trees](../architecture/semantic-ui.md#extension-trees).

### 9. Tree inline editing ✅
Done: see [extension trees](../architecture/semantic-ui.md#extension-trees).
