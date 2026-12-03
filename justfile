set default-list := true

# Format Rust sources
fmt:
    cargo fmt

# Lint all Rust targets
lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings
    scripts/check-parks.sh


# Run all Rust tests, each in its own process
test:
    cargo nextest run --workspace --all-targets

# Run the Rust tests and report per-test, per-binary, and per-module timings
test-timings log="test.log":
    scripts/test-timings.py {{log}}

# Time a file walk over a directory in release mode
walk-bench directory runs="5":
    cargo run --release -p knot-model --example walk_bench -- {{directory}} {{runs}}

# Time a text search over a directory against rg with hyperfine (flags: -i, -w, -F)
grep-bench directory pattern *flags:
    @just _grep-bench "" {{quote(directory)}} {{quote(pattern)}} {{flags}}

# The same with the file cache purged before each run (asks for sudo first)
grep-bench-cold directory pattern *flags:
    sudo -v
    @just _grep-bench "sync && sudo purge" {{quote(directory)}} {{quote(pattern)}} {{flags}}

_grep-bench prepare directory pattern *flags:
    cargo build --release -p knot-model --example grep_bench
    target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
    hyperfine --warmup {{ if prepare == "" { "2" } else { "0" } }} --runs 5 \
        {{ if prepare == "" { "" } else { "--prepare " + quote(prepare) } }} \
        -n knot "$target/release/examples/grep_bench {{quote(directory)}} {{quote(pattern)}} {{flags}}" \
        -n rg "rg --json --hidden -g '!.git' {{flags}} {{quote(pattern)}} {{quote(directory)}}"

# Write the large-file performance fixtures into <target>/perf/fixtures
perf-fixtures:
    target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
    cargo run --release -p knot-model --example perf_fixtures -- "$target/perf/fixtures"

# Print memory after each step of opening a Rust file in a buffer model (text, buffer, parse, queries)
syntax-memory path:
    cargo run --release -p knot-model --example syntax_memory -- {{quote(join(invocation_directory(), path))}}

# Time a release launch until it has painted (and shown path) in a throwaway profile, then print one run's milestones; KNOT_PERF_PROFILE names a profile to copy in before each run
perf-startup path="":
    cargo build --release -p knot-app
    target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
    profile="$target/perf/profile" && \
    prepare="rm -rf '$profile' && mkdir -p '$profile'{{ if env("KNOT_PERF_PROFILE", "") == "" { "" } else { " && cp -R " + quote(env("KNOT_PERF_PROFILE") / ".") + " '$profile'" } }}" && \
    launch="env -u XDG_CONFIG_HOME HOME='$profile' KNOT_PERF_QUIT=1 '$target/release/knot'{{ if path == "" { "" } else { " " + quote(join(invocation_directory(), path)) } }}" && \
    hyperfine --warmup 2 --runs 10 --prepare "$prepare" -n knot "$launch" && \
    sh -c "$prepare" && KNOT_LOG=knot::perf=info sh -c "$launch" 2>/dev/null && \
    grep 'knot::perf' "$profile/Library/Logs/Knot/knot.log"

# Time keystroke to frame in a running app's window (name or bundle id), the same way for every editor: [-v] <app> [presses] [type|page]
[positional-arguments]
perf-latency +args:
    target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
    mkdir -p "$target/perf" && \
    swiftc -O scripts/perf-latency.swift -o "$target/perf/perf-latency" && \
    "$target/perf/perf-latency" "$@"

# Time launch to settled content and read memory of an app (name, bundle id, or executable), the same way for every editor: [-v] [-f directory] [-s seconds] [-n runs] [--prepare command] <app> [file] [-- app arguments]
[positional-arguments]
perf-open +args:
    target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
    mkdir -p "$target/perf" && \
    swiftc -O scripts/perf-open.swift -o "$target/perf/perf-open" && \
    "$target/perf/perf-open" "$@"

# The same for a release Knot in a fresh throwaway profile per run: [path]
perf-open-knot path="":
    cargo build --release -p knot-app
    target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') && \
    profile="$target/perf/profile" && \
    mkdir -p "$target/perf" && \
    swiftc -O scripts/perf-open.swift -o "$target/perf/perf-open" && \
    env -u XDG_CONFIG_HOME HOME="$profile" "$target/perf/perf-open" --prepare "rm -rf '$profile' && mkdir -p '$profile'" \
        "$target/release/knot"{{ if path == "" { "" } else { " " + quote(join(invocation_directory(), path)) } }}

# Run the core-operation benchmarks (Criterion; save a baseline with `just bench -- --save-baseline <name>`)
bench *args:
    cargo bench -p knot-core -p knot-model -- {{args}}

# Run the benchmarks once each, to prove they compile and run
bench-smoke:
    cargo bench -p knot-core -p knot-model -- --test

# Regenerate the libghostty-vt bindings in knot-terminal (needs bindgen-cli and libclang)
libghostty-bindings:
    scripts/libghostty-bindings.sh

# Vendor a grammar from its release in crates/knot-grammars/grammars/sources.toml (needs the tree-sitter CLI when the tag lacks parser.c)
vendor-grammar id:
    scripts/vendor-grammar.py {{id}}

# Run Knot
run:
    cargo run -p knot-app

# Build a local macOS app bundle
app:
    scripts/build-macos-app.sh

# Build a release macOS app bundle
app-release:
    scripts/build-macos-app.sh --release

# Archive the release app as a nightly (the version defaults to the current UTC time)
app-package version=`date -u +nightly.%Y%m%d.%H%M`:
    scripts/package-macos-app.sh {{version}}

# Type-check and test extension packages
ext:
    scripts/check-extensions.sh

# Lint the GitHub Actions workflows and test the cask and release notes scripts
check-ci-setup:
    actionlint
    scripts/test-render-cask.sh
    scripts/test-release-notes.sh

# Format, lint, and test all Rust targets, extension packages, and workflows
check: fmt lint test ext check-ci-setup bench-smoke
