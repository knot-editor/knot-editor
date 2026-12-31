#!/usr/bin/env bash
# Fail on gpui test calls that have a wrapper:
# - `run_until_parked` and `advance_clock`, outside the test driver: tests call
#   `test_support::settle`, which also waits for the extension packages, and
#   `test_support::advance`, which settles after moving the clock. Clippy cannot
#   enforce this, because `#[gpui::test]` expands to the first call.
# - `add_window_view`, which leaks the application: tests call the driver's
#   `window_view`.
set -euo pipefail

cd "$(dirname "$0")/.."
allowed=src/app/product/driver/mod.rs
failed=0

reject() {
    if hits=$(git grep -n --untracked "$1" -- '*.rs' ":(exclude)$allowed"); then
        echo "$hits"
        echo "error: call $2 instead" >&2
        failed=1
    fi
}

reject run_until_parked test_support::settle
reject advance_clock test_support::advance
# The parenthesis or turbofish leaves comments that name the method alone.
reject 'add_window_view[(:]' crate::app::driver::window_view
exit "$failed"
