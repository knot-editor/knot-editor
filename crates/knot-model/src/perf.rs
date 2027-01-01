//! Startup, document-open, and file-index milestones: `tracing` events under the target
//! `knot::perf`, each carrying the milliseconds since process start.
//! `KNOT_LOG=knot::perf=info` shows them; the default log filter hides them.
//!
//! The per-key frame trace is `debug` events under the same target
//! (`KNOT_LOG=knot::perf=debug`): each carries `mach_ms`, the system's
//! monotonic uptime clock in milliseconds, the clock `scripts/perf-latency.swift`
//! prints its press and frame times in.
//!
//! Work whose amount tests bound is `trace` events under the same target,
//! each naming the work and carrying what it was done for. [`testing`] counts
//! them.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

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

/// The monotonic uptime clock (`mach_absolute_time`) in milliseconds, to a
/// microsecond. Without that clock it counts from process start.
pub fn mach_ms() -> f64 {
    #[cfg(target_os = "macos")]
    #[allow(deprecated, reason = "libc's mach bindings are all marked for mach2")]
    let elapsed = {
        static TIMEBASE: OnceLock<(u64, u64)> = OnceLock::new();
        let (numer, denom) = *TIMEBASE.get_or_init(|| {
            let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
            // SAFETY: `info` is a valid out pointer.
            unsafe { libc::mach_timebase_info(&mut info) };
            (u64::from(info.numer), u64::from(info.denom.max(1)))
        });
        // SAFETY: takes no arguments.
        let ticks = u128::from(unsafe { libc::mach_absolute_time() });
        Duration::from_nanos((ticks * u128::from(numer) / u128::from(denom)) as u64)
    };
    #[cfg(not(target_os = "macos"))]
    let elapsed = since_start();
    (elapsed.as_secs_f64() * 1_000_000.0).round() / 1000.0
}

/// Trace a key arriving from `source`: the keystroke intercept or `insertText:`.
pub fn trace_key(source: &str) {
    tracing::debug!(target: "knot::perf", mach_ms = mach_ms(), source, "key");
}

/// Trace an editor render.
pub fn trace_render() {
    tracing::debug!(target: "knot::perf", mach_ms = mach_ms(), "render");
}

/// Trace a paint of the editor `view`, an entity ID, with the buffer
/// `revision`, `selection` (anchor and head byte offsets), and `syntax`
/// generation it painted.
pub fn trace_paint(view: u64, revision: u64, selection: (usize, usize), syntax: Option<u64>) {
    let (anchor, head) = selection;
    tracing::debug!(
        target: "knot::perf",
        mach_ms = mach_ms(),
        view,
        revision,
        anchor,
        head,
        syntax = syntax.map_or(-1, |generation| generation as i64),
        "paint"
    );
}

/// Trace the end of a frame that drew an editor.
pub fn trace_frame_end() {
    tracing::debug!(target: "knot::perf", mach_ms = mach_ms(), "frame end");
}

/// Trace a read of the whole text of `buffer`, a text buffer's instance ID.
pub fn trace_whole_text_read(buffer: u64) {
    tracing::trace!(target: "knot::perf", mach_ms = mach_ms(), buffer, "whole text read");
}

/// Trace a syntax highlight query of `buffer`, a text buffer's instance ID.
pub fn trace_syntax_query(buffer: u64) {
    tracing::trace!(target: "knot::perf", mach_ms = mach_ms(), buffer, "syntax query");
}

/// Trace a render of a whole window's workbench.
pub fn trace_window_draw() {
    tracing::trace!(target: "knot::perf", mach_ms = mach_ms(), "window draw");
}

/// Trace an extension's request for the host `operation`.
pub fn trace_host_request(operation: &str) {
    tracing::trace!(target: "knot::perf", mach_ms = mach_ms(), operation, "host request");
}

/// Trace a request to quit the application.
pub fn trace_quit() {
    tracing::trace!(target: "knot::perf", mach_ms = mach_ms(), "quit");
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
    fn the_mach_clock_is_monotonic_and_in_milliseconds() {
        let first = mach_ms();
        std::thread::sleep(Duration::from_millis(5));
        let second = mach_ms();
        assert!(
            (4.0..1000.0).contains(&(second - first)),
            "{first} {second}"
        );
    }

    #[test]
    fn trace_events_carry_their_fields() {
        use std::sync::{Arc, Mutex};
        #[derive(Clone, Default)]
        struct Captured(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Captured {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        testing::keep_callsites_visible_to_scoped_subscribers();
        let captured = Captured::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer({
                let captured = captured.clone();
                move || captured.clone()
            })
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            trace_key("insert_text");
            trace_render();
            trace_paint(5, 7, (3, 4), Some(2));
            trace_frame_end();
        });
        let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<_> = log.lines().collect();
        assert_eq!(lines.len(), 4, "{log}");
        assert!(lines[0].contains("key") && lines[0].contains("source=\"insert_text\""));
        assert!(lines[1].contains("render"));
        assert!(
            lines[2].contains("view=5 revision=7 anchor=3 head=4 syntax=2"),
            "{}",
            lines[2]
        );
        assert!(lines[3].contains("frame end"));
        assert!(
            lines
                .iter()
                .all(|line| line.contains("knot::perf") && line.contains("mach_ms="))
        );
    }

    #[test]
    fn counts_cover_this_thread_from_start_to_drop() {
        trace_syntax_query(1);
        let counts = testing::TraceCounts::start();
        trace_syntax_query(1);
        trace_syntax_query(2);
        trace_syntax_query(1);
        trace_whole_text_read(1);
        trace_key("keystroke");
        std::thread::spawn(|| trace_syntax_query(1)).join().unwrap();
        assert_eq!(counts.count("syntax query"), 3);
        assert_eq!(counts.count_with("syntax query", "buffer", 1), 2);
        assert_eq!(counts.values("syntax query", "buffer"), ["1", "2", "1"]);
        assert_eq!(counts.count("whole text read"), 1);
        assert_eq!(counts.values("key", "source"), ["keystroke"]);

        drop(counts);
        trace_syntax_query(1);
        let counts = testing::TraceCounts::start();
        assert_eq!(counts.count("syntax query"), 0);
    }

    #[test]
    fn the_clock_runs_from_the_first_mark() {
        mark_process_start();
        let first = since_start();
        mark_process_start();
        assert!(since_start() >= first);
    }
}
