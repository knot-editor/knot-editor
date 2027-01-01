//! Controls through which tests configure, drive, and observe the scheduler.

use super::*;

/// Upper bound for every blocking wait in tests, so a lost message fails the
/// test instead of hanging it.
pub const TEST_WAIT: Duration = Duration::from_secs(30);

/// Blocks on a oneshot for at most [`TEST_WAIT`]; an error means its sender
/// was dropped.
pub(crate) fn recv_bounded<T>(receiver: &mut oneshot::Receiver<T>) -> Result<T, ()> {
    use oneshot::error::TryRecvError;
    let deadline = Instant::now() + TEST_WAIT;
    loop {
        match receiver.try_recv() {
            Ok(value) => return Ok(value),
            Err(TryRecvError::Closed) => return Err(()),
            Err(TryRecvError::Empty) if Instant::now() >= deadline => {
                panic!("timed out waiting for a result")
            }
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// Point-in-time scheduler diagnostics for one extension lifetime.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionDiagnostics {
    pub key: ExtensionKey,
    pub state: ExtensionState,
    pub queue_depth: usize,
    pub max_queue_depth: usize,
    pub turn_count: u64,
    pub worker_movements: u64,
    pub max_enqueue_to_start_lag: Duration,
}

/// Point-in-time diagnostics for one bounded scheduler pool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchedulerDiagnostics {
    pub worker_count: usize,
    pub ready_queue_depth: usize,
    pub queue_depth: usize,
    pub max_queue_depth: usize,
    pub turn_count: u64,
    pub worker_movements: u64,
    pub max_enqueue_to_start_lag: Duration,
    pub shutting_down: bool,
    pub extensions: Vec<ExtensionDiagnostics>,
}

impl PoolConfig {
    /// One worker and a fresh manual timer driver.
    pub fn single_worker() -> Self {
        Self::with_manual_timers(NonZeroUsize::MIN)
    }

    /// A fresh manual timer driver that nothing advances.
    pub fn with_manual_timers(workers: NonZeroUsize) -> Self {
        Self::new(workers, Arc::new(crate::timers::ManualTimers::new()))
    }
}

impl<W> StateMachine<W> {
    pub fn next_turn(&mut self) -> Option<Turn<W>> {
        self.next_turn_on_worker(0)
    }

    pub fn state(&self, key: ExtensionKey) -> Result<&ExtensionState, SchedulerError> {
        Ok(&self.extension(key)?.state)
    }

    pub(super) fn diagnostics(&self, worker_count: usize) -> SchedulerDiagnostics {
        let mut extensions = self
            .extensions
            .values()
            .map(|extension| ExtensionDiagnostics {
                key: extension.key,
                state: extension.state.clone(),
                queue_depth: extension.queue_depth(),
                max_queue_depth: extension.max_queue_depth,
                turn_count: extension.turn_count,
                worker_movements: extension.worker_movements,
                max_enqueue_to_start_lag: extension.max_enqueue_to_start_lag,
            })
            .collect::<Vec<_>>();
        extensions.sort_by_key(|extension| extension.key.extension.value());
        SchedulerDiagnostics {
            worker_count,
            ready_queue_depth: self.ready.len(),
            queue_depth: self.queue_depth(),
            max_queue_depth: self.max_queue_depth,
            turn_count: self.turn_count,
            worker_movements: self.worker_movements,
            max_enqueue_to_start_lag: self.max_enqueue_to_start_lag,
            shutting_down: self.shutting_down,
            extensions,
        }
    }
}

impl<W> SchedulerHandle<W> {
    pub fn state(&self, key: ExtensionKey) -> Result<ExtensionState, SchedulerError> {
        self.shared.state.lock().state(key).cloned()
    }
}

impl<W: Send + 'static> SchedulerPool<W> {
    pub fn worker_count(&self) -> usize {
        self.workers.lock().len()
    }

    pub fn diagnostics(&self) -> SchedulerDiagnostics {
        let worker_count = self.worker_count();
        self.handle.shared.state.lock().diagnostics(worker_count)
    }
}
