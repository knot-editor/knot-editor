//! The view state each file had when its last editor closed, which a new
//! editor of the file reopens with.
//!
//! One row per resource URI in the application state database, pruned to the
//! most recently used files.

use crate::{
    editor::EditorViewState,
    state_database::{DebouncedWrite, KeyedStore},
};

/// How many files keep a remembered view state.
pub const CAPACITY: usize = 1000;

#[derive(Clone)]
pub struct ViewStateMemory {
    store: KeyedStore<EditorViewState>,
}

impl ViewStateMemory {
    pub fn new(store: KeyedStore<EditorViewState>) -> Self {
        Self { store }
    }

    /// The state remembered for `uri`, marking the file as used at `now`.
    pub fn recall(&self, uri: &str, now: i64) -> (Option<EditorViewState>, Option<DebouncedWrite>) {
        let state = self.store.get(uri);
        let write = state.as_ref().and_then(|_| self.store.touch(uri, now));
        (state, write)
    }

    /// Remember `state` for `uri` as used at `now`, forgetting the least
    /// recently used files beyond [`CAPACITY`].
    pub fn remember(&self, uri: &str, state: EditorViewState, now: i64) -> Option<DebouncedWrite> {
        self.store.put(uri, state, now, CAPACITY)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::state_database::StateDatabase;

    fn state(caret: usize) -> EditorViewState {
        EditorViewState {
            anchor: caret,
            caret,
            top: 0,
            scroll_x: 0.0,
            folds: std::iter::once(1..4).collect(),
        }
    }

    fn memory() -> ViewStateMemory {
        ViewStateMemory::new(StateDatabase::in_memory().keyed("view_state", 1, Duration::ZERO))
    }

    #[test]
    fn a_remembered_state_is_recalled() {
        let memory = memory();
        assert_eq!(memory.recall("file:///a", 1).0, None);
        memory.remember("file:///a", state(5), 2);
        assert_eq!(memory.recall("file:///a", 3).0, Some(state(5)));
        memory.remember("file:///a", state(9), 4);
        assert_eq!(memory.recall("file:///a", 5).0, Some(state(9)));
    }

    #[test]
    fn the_capacity_forgets_the_least_recently_used_file() {
        let memory = memory();
        for index in 0..CAPACITY {
            memory.remember(&format!("file:///{index}"), state(index), index as i64);
        }
        // Recalling the oldest file spares it from the next prune.
        memory.recall("file:///0", CAPACITY as i64);
        memory.remember("file:///new", state(0), CAPACITY as i64 + 1);
        assert_eq!(memory.recall("file:///1", 0).0, None);
        assert!(memory.recall("file:///0", 0).0.is_some());
        assert!(memory.recall("file:///new", 0).0.is_some());
    }
}
