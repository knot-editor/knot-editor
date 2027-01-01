//! Controls through which tests receive engine events and observe the
//! runtime pool.

use super::*;

impl EngineEventInbox {
    pub fn receive_timeout(&mut self, timeout: Duration) -> Option<EngineEvent> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.receiver.try_recv() {
                Ok(event) => return Some(event),
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::yield_now();
                }
            }
        }
    }
}

impl RuntimePool {
    /// Panics if the extension's lifecycle ends in failure while a test awaits a
    /// request: that always means the fixture never reached the expected call,
    /// and hiding the failure behind a generic missing-request panic makes the
    /// cause much harder to find.
    fn lifecycle_failure_while_waiting(reason: &LifecycleEnd) {
        match reason {
            LifecycleEnd::Failed(failure) => panic!(
                "extension failed while a request was expected: {}",
                failure.message()
            ),
            LifecycleEnd::StartupFailed => {
                panic!("extension startup failed while a request was expected")
            }
            LifecycleEnd::Unloaded | LifecycleEnd::Shutdown => {}
        }
    }

    pub fn receive_request(&self) -> Option<HostRequest> {
        match self.receive_request_timeout(crate::scheduler::TEST_WAIT) {
            Some(request) => Some(request),
            None => panic!("no host request arrived (timed out or the event channel closed)"),
        }
    }

    pub fn receive_request_timeout(&self, timeout: Duration) -> Option<HostRequest> {
        let deadline = Instant::now() + timeout;
        loop {
            let event = self.events.lock().as_mut()?.try_recv();
            match event {
                Ok(EngineEvent::Request(request)) => return Some(request),
                Ok(EngineEvent::LifecycleEnded { reason, .. }) => {
                    Self::lifecycle_failure_while_waiting(&reason)
                }
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return None,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::yield_now();
                }
            }
        }
    }

    pub fn buffer_change_queue_metrics(
        &self,
        key: ExtensionKey,
    ) -> Result<BufferChangeQueueMetrics, RuntimePoolError> {
        Ok(self.capsule(key)?.local_state.buffer_changes.lock().metrics)
    }

    pub fn diagnostics(&self) -> crate::scheduler::SchedulerDiagnostics {
        self.scheduler
            .as_ref()
            .expect("runtime pool is active")
            .diagnostics()
    }

    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }
}
