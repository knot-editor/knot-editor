//! Scheduler-visible extension lifecycle state.

use std::sync::Arc;

/// The scheduler-visible state of one extension lifetime.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionState {
    Loading,
    Idle,
    Queued,
    Running,
    AwaitingHostWork,
    Stopping,
    Failed(Failure),
}

/// A terminal extension-local failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Failure {
    cause: FailureCause,
    message: Arc<str>,
    task: Option<Arc<str>>,
}

/// What made an extension lifetime fail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureCause {
    /// The extension exceeded its JavaScript heap limit.
    OutOfMemory,
    /// Anything else: forced termination, an engine panic, a broken invariant.
    Other,
}

impl Failure {
    pub fn new(message: impl Into<Arc<str>>) -> Self {
        Self::with_cause(FailureCause::Other, message)
    }

    pub fn with_cause(cause: FailureCause, message: impl Into<Arc<str>>) -> Self {
        Self {
            cause,
            message: message.into(),
            task: None,
        }
    }

    /// This failure, naming the task that was running when it happened.
    pub fn with_task(self, task: Option<Arc<str>>) -> Self {
        Self { task, ..self }
    }

    pub fn cause(&self) -> FailureCause {
        self.cause
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// The label of the turn that was running, such as `command foo`.
    pub fn task(&self) -> Option<&str> {
        self.task.as_deref()
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}
