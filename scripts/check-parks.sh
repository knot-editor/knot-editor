#!/usr/bin/env bash
# Fail on `run_until_parked` and `advance_clock` outside the test driver: tests
# call `test_support::settle`, which also waits for the extension packages, and
# `test_support::advance`, which settles after moving the clock.
# Clippy cannot enforce this, because `#[gpui::test]` expands to the first call.
set -euo pipefail

cd "$(dirname "$0")/.."
allowed=src/app/product/driver/mod.rs
failed=0

reject() {
    if hits=$(git grep -n --untracked "$1" -- '*.rs' ":(exclude)$allowed"); then
        echo "$hits"
        echo "error: call test_support::$2 instead of $1" >&2
        failed=1
    fi
}

reject run_until_parked settle
reject advance_clock advance
exit "$failed"
