set default-list := true

# Format, lint, and test all Rust targets, extension packages, and workflows
check: fmt ext lint test check-ci-setup

# Install the pinned extension toolchain when missing or older than the lockfile
[private]
ext-deps:
    @if [ ! -f scripts/extensions/node_modules/.package-lock.json ] || [ scripts/extensions/package-lock.json -nt scripts/extensions/node_modules/.package-lock.json ]; then \
        npm --prefix scripts/extensions ci --ignore-scripts --no-audit --no-fund; \
    fi

# Lint all Rust targets
lint: ext-deps
    cargo clippy --locked --workspace --all-targets -- -D warnings
    scripts/check-test-calls.sh
    node scripts/check-test-gates.mjs

# Run all Rust tests, each in its own process, then sweep the build directory
test: ext-deps
    cargo nextest run --workspace --tests
    node scripts/sweep-target.mjs

# Delete stale debug artifacts from Cargo's build directory
sweep:
    node scripts/sweep-target.mjs

# Delete stale release artifacts from Cargo's build directory
sweep-release:
    node scripts/sweep-target.mjs --release

# Lint the GitHub Actions workflows and test the cask, release notes, sweep, and test-gate scripts
check-ci-setup:
    actionlint
    scripts/test-render-cask.sh
    scripts/test-release-notes.sh
    node --test scripts/test-sweep-target.mjs scripts/test-check-test-gates.mjs

# Format Rust sources
fmt:
    cargo fmt

# Type-check and test extension packages
ext:
    scripts/check-extensions.sh

# Regenerate the TypeScript types of the host operations' arguments
operation-types: ext-deps
    KNOT_UPDATE_OPERATION_TYPES=1 cargo nextest run -p knot generated_operation_types_are_current

# Run Knot
run: ext-deps
    cargo run -p knot-app

# Build a local macOS app bundle
app: ext-deps
    scripts/build-macos-app.sh

# Build a release macOS app bundle
app-release: ext-deps
    scripts/build-macos-app.sh --release
