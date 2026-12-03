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
    scripts/vendor-grammar.sh {{id}}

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
