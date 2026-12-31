mod arguments;
mod config;
mod console;
mod limits;
mod packages;
mod runtime;
mod timers;

use super::*;
use crate::scheduler::TEST_WAIT;
use crate::{
    lifecycle::ExtensionState,
    module_graph::{ConfigPhase, ModuleGraph},
};
use knot_protocol::ExtensionLifecycleId;
use knot_protocol::declarations::HostArguments;
use knot_protocol::{BufferChange, BufferHandle, BufferSubscriptionId, ExtensionId};
use std::{
    collections::HashSet,
    pin::pin,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use std::{num::NonZeroUsize, sync::mpsc, thread::ThreadId};

fn key(extension: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(extension), ExtensionLifecycleId::new(1))
}

fn package_graph(root: &str, entry: &str, files: &[(&str, &str)]) -> ModuleGraph {
    ModuleGraph::new(
        root,
        entry,
        files
            .iter()
            .map(|(path, source)| ((*path).into(), Arc::from(*source)))
            .collect(),
    )
    .unwrap()
}

fn config_graph(entries: &[&str], files: &[(&str, &str)]) -> ModuleGraph {
    ModuleGraph::with_entries(
        "file:///config/knot/",
        entries,
        files
            .iter()
            .map(|(path, source)| ((*path).into(), Arc::from(*source)))
            .collect(),
    )
    .unwrap()
}

fn wait_for_state(pool: &RuntimePool, key: ExtensionKey, expected: ExtensionState) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = pool.scheduler_handle.state(key).unwrap();
        if state == expected {
            return;
        }
        assert!(Instant::now() < deadline, "state remained {state:?}");
        std::thread::yield_now();
    }
}

/// Runs `source` as a root queued after every expiry delivered so far.
fn run(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> String {
    pool.execute(runtime, "file:///timers/run.js", source)
        .unwrap()
        .wait()
        .unwrap()
        .value
        .to_string()
}
