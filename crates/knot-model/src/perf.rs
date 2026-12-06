//! Startup, document-open, and file-index milestones: `tracing` events under the target
//! `knot::perf`, each carrying the milliseconds since process start.
//! `KNOT_LOG=knot::perf=info` shows them; the default log filter hides them.
//!
//! The per-key frame trace is `debug` events under the same target
//! (`KNOT_LOG=knot::perf=debug`): each carries `mach_ms`, the system's
//! monotonic uptime clock in milliseconds, the clock `scripts/perf-latency.swift`
//! prints its press and frame times in.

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

/// Trace an editor paint of buffer `revision`, with the `selection` (anchor
/// and head byte offsets) and `syntax` generation it painted.
pub fn trace_paint(revision: u64, selection: (usize, usize), syntax: Option<u64>) {
    let (anchor, head) = selection;
    tracing::debug!(
        target: "knot::perf",
        mach_ms = mach_ms(),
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
            trace_paint(7, (3, 4), Some(2));
            trace_frame_end();
        });
        let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<_> = log.lines().collect();
        assert_eq!(lines.len(), 4, "{log}");
        assert!(lines[0].contains("key") && lines[0].contains("source=\"insert_text\""));
        assert!(lines[1].contains("render"));
        assert!(
            lines[2].contains("revision=7 anchor=3 head=4 syntax=2"),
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
    fn the_clock_runs_from_the_first_mark() {
        mark_process_start();
        let first = since_start();
        mark_process_start();
        assert!(since_start() >= first);
    }
}
