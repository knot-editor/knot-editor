//! A timer driver for tests.

use super::*;

/// A driver advanced by hand, so tests never wait on the wall clock.
#[derive(Clone, Default)]
pub struct ManualTimers {
    state: Arc<parking_lot::Mutex<ManualState>>,
}

#[derive(Default)]
struct ManualState {
    now: Duration,
    next: u64,
    waits: std::collections::BTreeMap<(Duration, u64), Box<dyn FnOnce() + Send>>,
}

impl ManualTimers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Moves time forward, then calls back every wait that is due, in
    /// deadline order and then in start order. A wait started meanwhile
    /// counts from the new time, so a callback re-arming from a worker
    /// cannot race this advance.
    pub fn advance(&self, by: Duration) {
        let due = {
            let mut state = self.state.lock();
            state.now += by;
            let now = state.now;
            let later = state.waits.split_off(&(now, u64::MAX));
            std::mem::replace(&mut state.waits, later)
        };
        for expire in due.into_values() {
            expire();
        }
    }

    /// How many waits are in progress.
    pub fn pending(&self) -> usize {
        self.state.lock().waits.len()
    }
}

struct ManualWait {
    state: std::sync::Weak<parking_lot::Mutex<ManualState>>,
    key: (Duration, u64),
}

impl Drop for ManualWait {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            let removed = state.lock().waits.remove(&self.key);
            drop(removed);
        }
    }
}

impl TimerDriver for ManualTimers {
    fn start(&self, delay: Duration, expire: Box<dyn FnOnce() + Send>) -> TimerGuard {
        let mut state = self.state.lock();
        let key = (state.now + delay, state.next);
        state.next += 1;
        state.waits.insert(key, expire);
        TimerGuard::new(ManualWait {
            state: Arc::downgrade(&self.state),
            key,
        })
    }
}
