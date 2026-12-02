#!/usr/bin/env bash
# Fail on `run_until_parked` outside the test driver: tests call
# `test_support::settle`, which also waits for the extension packages.
# Clippy cannot enforce this, because `#[gpui::test]` expands to the call.
set -euo pipefail

cd "$(dirname "$0")/.."
allowed=src/app/product/driver/mod.rs

if hits=$(git grep -n --untracked 'run_until_parked' -- '*.rs' ":(exclude)$allowed"); then
    echo "$hits"
    echo "error: call test_support::settle instead of run_until_parked" >&2
    exit 1
fi
