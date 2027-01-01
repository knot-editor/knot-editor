//! Controls through which tests configure, drain, and observe the extension
//! pool.

use super::*;

impl ExtensionConfig {
    pub const fn with_heap_limit(heap_limit_bytes: usize) -> Self {
        Self(engine::IsolateConfig::with_heap_limit(heap_limit_bytes))
    }
}

impl ExtensionEventInbox {
    pub(super) fn receive_timeout(
        &mut self,
        timeout: std::time::Duration,
    ) -> Option<ExtensionEvent> {
        self.0.receive_timeout(timeout).map(|event| match event {
            EngineEvent::Request(request) => ExtensionEvent::Request(request),
            EngineEvent::LifecycleEnded { key, reason } => ExtensionEvent::LifecycleEnded {
                key,
                reason: match reason {
                    LifecycleEnd::StartupFailed => ExtensionExit::StartupFailed,
                    LifecycleEnd::Unloaded => ExtensionExit::Unloaded,
                    LifecycleEnd::Failed(failure) => ExtensionExit::Failed(failure),
                    LifecycleEnd::Shutdown => ExtensionExit::Shutdown,
                },
            },
        })
    }
}

impl ExtensionPool {
    pub fn diagnostics(&self) -> crate::scheduler::SchedulerDiagnostics {
        self.engine.diagnostics()
    }

    pub fn shutdown(self) {
        self.engine.shutdown();
    }
}
