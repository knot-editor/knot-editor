//! Counts the `knot::perf` events a test causes.

use std::{
    fmt,
    sync::{Arc, Mutex, OnceLock},
};

use tracing::{
    Dispatch, Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    level_filters::LevelFilter,
    span,
    subscriber::{DefaultGuard, NoSubscriber},
};

/// Keeps a second dispatcher alive for the whole test process.
static SECOND_DISPATCHER: OnceLock<Dispatch> = OnceLock::new();

/// Call before a test installs a thread-local subscriber. While a single
/// dispatcher is live, `tracing` caches a callsite's interest from whichever
/// thread reaches it first, so a parallel test without a subscriber disables
/// the callsite for the test that captures it. A second live dispatcher makes
/// `tracing` consult every dispatcher instead.
pub fn keep_callsites_visible_to_scoped_subscribers() {
    SECOND_DISPATCHER.get_or_init(|| Dispatch::new(NoSubscriber::default()));
}

/// The `knot::perf` events of every level emitted on this thread since
/// [`TraceCounts::start`]. It is the thread's subscriber until dropped, so
/// one started while another lives takes the events from it.
pub struct TraceCounts {
    events: Arc<Mutex<Vec<Recorded>>>,
    _guard: DefaultGuard,
}

impl TraceCounts {
    #[must_use]
    pub fn start() -> Self {
        keep_callsites_visible_to_scoped_subscribers();
        let events = Arc::default();
        let recorder = Recorder {
            events: Arc::clone(&events),
        };
        Self {
            events,
            _guard: tracing::subscriber::set_default(recorder),
        }
    }

    /// How many events named `name` were emitted.
    pub fn count(&self, name: &str) -> usize {
        let events = self.events.lock().unwrap();
        events.iter().filter(|event| event.name == name).count()
    }

    /// How many events named `name` carried `value` in `field`.
    pub fn count_with(&self, name: &str, field: &str, value: impl fmt::Display) -> usize {
        let value = value.to_string();
        self.values(name, field)
            .iter()
            .filter(|recorded| **recorded == value)
            .count()
    }

    /// What `field` held in each event named `name`, in order.
    pub fn values(&self, name: &str, field: &str) -> Vec<String> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter(|event| event.name == name)
            .flat_map(|event| &event.fields)
            .filter(|(recorded, _)| *recorded == field)
            .map(|(_, value)| value.clone())
            .collect()
    }
}

/// One event: its message and its other fields.
#[derive(Default)]
struct Recorded {
    name: String,
    fields: Vec<(&'static str, String)>,
}

impl Visit for Recorded {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.name = value.to_owned(),
            name => self.fields.push((name, value.to_owned())),
        }
    }
}

struct Recorder {
    events: Arc<Mutex<Vec<Recorded>>>,
}

impl Subscriber for Recorder {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event() && metadata.target() == "knot::perf"
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(Level::TRACE.into())
    }

    fn event(&self, event: &Event<'_>) {
        let mut recorded = Recorded::default();
        event.record(&mut recorded);
        self.events.lock().unwrap().push(recorded);
    }

    // `enabled` rejects every span.
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}
