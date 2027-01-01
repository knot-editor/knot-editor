//! The product test driver behind [`crate::test_support`]: the real
//! application started headless, driven and observed through plain values.

pub(crate) mod application;
pub(crate) mod editing;
pub(crate) mod editor;
pub(in crate::app::product) mod headless;
pub(crate) mod host_events;
pub(crate) mod product;
pub(in crate::app::product) mod setup;
pub(in crate::app::product) mod test_tool;
pub(crate) mod window;
#[cfg(test)]
pub(crate) use setup::{install_host, install_host_with_storage, install_test_shell, window_view};

use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext};

use super::KnotWindow;

/// How long a run may take to settle before the test fails.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Fail on a key that names the platform modifier directly: `cmd-` is the
/// super key on Linux, so a test would pass on macOS and fail on CI.
/// `secondary-` is cmd on macOS and ctrl elsewhere.
#[track_caller]
pub(super) fn assert_portable_key(key: &str) {
    let mut parts = key.split('-').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return;
        }
        assert!(
            !["cmd", "super", "win"]
                .iter()
                .any(|name| part.eq_ignore_ascii_case(name)),
            "the key `{key}` names the platform modifier; press `secondary-` instead",
        );
    }
}

/// Run until `ready` holds, failing after ten seconds.
///
/// Between checks the thread blocks instead of spinning: on the extension
/// pool's next finished turn while a package works, and otherwise briefly on
/// the clock for events the pool does not report, such as the file watcher
/// and PTYs.
#[track_caller]
pub fn wait_until(cx: &mut TestAppContext, ready: impl FnMut(&mut TestAppContext) -> bool) {
    assert!(poll_until(cx, ready), "the condition never held");
}

/// Run until `probe` returns `expected`, failing after ten seconds with the
/// last value it returned next to the expected one. Waits like `wait_until`.
#[track_caller]
pub fn wait_until_eq<T: PartialEq<E> + std::fmt::Debug, E: std::fmt::Debug>(
    cx: &mut TestAppContext,
    mut probe: impl FnMut(&mut TestAppContext) -> T,
    expected: E,
) {
    let mut last = None;
    let held = poll_until(cx, |cx| {
        let value = probe(cx);
        let held = value == expected;
        last = Some(value);
        held
    });
    assert!(
        held,
        "the condition never held\n  expected: {expected:?}\n  observed: {last:?}"
    );
}

/// Whether `ready` held before the ten-second deadline.
fn poll_until(cx: &mut TestAppContext, mut ready: impl FnMut(&mut TestAppContext) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        // The pool can appear while a test waits, so look it up each time.
        let pool = cx.read(crate::app::extensions::host::pool);
        let finished = pool.as_ref().map(|pool| pool.activity().finished_turns);
        cx.run_until_parked();
        if ready(cx) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        match (&pool, finished) {
            (Some(pool), Some(finished)) if pool.activity().busy => {
                pool.wait_for_turn(finished, Duration::from_millis(5));
            }
            _ => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// Run until the foreground is parked, without waiting for the packages: for
/// a test that holds a package's turn on purpose, which `settle` would wait
/// for until it timed out.
pub fn park(cx: &mut TestAppContext) {
    cx.run_until_parked();
}

/// Run until the foreground is parked and no package has a turn to run,
/// although some may still await host work, such as a request a test holds.
/// Without an extension pool it is a plain park, so any gpui test can use it.
pub fn settle(cx: &mut TestAppContext) {
    let Some(pool) = cx.read(crate::app::extensions::host::pool) else {
        cx.run_until_parked();
        return;
    };
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let before = pool.activity();
        cx.run_until_parked();
        let after = pool.activity();
        if after == before && !after.running {
            return;
        }
        if after.finished_turns == before.finished_turns {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                pool.wait_for_turn(after.finished_turns, remaining),
                "a package never parked"
            );
        }
    }
}

/// Move the fake clock forward by `by`, firing every timer that falls due,
/// then settle. The clock moves only here, never while something waits.
pub fn advance(cx: &mut TestAppContext, by: Duration) {
    cx.executor().advance_clock(by);
    settle(cx);
}

/// Run until `window` holds no keys and the extension pool is quiet: no
/// package has work in progress, and none finished a turn while the
/// foreground ran what it had.
pub(crate) fn settle_window(window: &Entity<KnotWindow>, cx: &mut TestAppContext) {
    let pool = cx.read(crate::app::extensions::host::pool);
    let Some(pool) = pool else {
        cx.run_until_parked();
        return;
    };
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let before = pool.activity();
        cx.run_until_parked();
        let after = pool.activity();
        let held = cx.read(|cx| window.read(cx).holds_keys());
        if after == before && !after.busy && !held {
            return;
        }
        if after.finished_turns == before.finished_turns {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                pool.wait_for_turn(after.finished_turns, remaining),
                "the window never settled: {}",
                if held {
                    "it still holds keys"
                } else {
                    "a package is still busy"
                }
            );
        }
    }
}
