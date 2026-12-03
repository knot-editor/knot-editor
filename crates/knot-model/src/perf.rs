//! Startup, document-open, and file-index milestones: `tracing` events under the target
//! `knot::perf`, each carrying the milliseconds since process start.
//! `KNOT_LOG=knot::perf=info` shows them; the default log filter hides them.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

static START: OnceLock<Instant> = OnceLock::new();

/// Record the process start. The first call wins; a milestone before any
/// call starts the clock itself.
pub fn mark_process_start() {
    START.get_or_init(Instant::now);
}

/// Log the milestone `name`.
pub fn milestone(name: &str) {
    let elapsed_ms = elapsed_ms(since_start());
    tracing::info!(target: "knot::perf", elapsed_ms, "{name}");
}

/// Log the milestone `name` of opening `document`.
pub fn document_milestone(name: &str, document: &str) {
    let elapsed_ms = elapsed_ms(since_start());
    tracing::info!(target: "knot::perf", elapsed_ms, document, "{name}");
}

fn since_start() -> Duration {
    START.get_or_init(Instant::now).elapsed()
}

/// `elapsed` in milliseconds, to a tenth.
fn elapsed_ms(elapsed: Duration) -> f64 {
    (elapsed.as_secs_f64() * 10_000.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_rounds_to_a_tenth_of_a_millisecond() {
        assert_eq!(elapsed_ms(Duration::ZERO), 0.0);
        assert_eq!(elapsed_ms(Duration::from_micros(1_234_567)), 1234.6);
        assert_eq!(elapsed_ms(Duration::from_micros(40)), 0.0);
    }

    #[test]
    fn the_clock_runs_from_the_first_mark() {
        mark_process_start();
        let first = since_start();
        mark_process_start();
        assert!(since_start() >= first);
    }
}
