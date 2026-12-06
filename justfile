set default-list := true

# Format, lint, and test all Rust targets, extension packages, and workflows
check: fmt ext lint test check-ci-setup

# Lint all Rust targets
lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings
    scripts/check-parks.sh

# Run all Rust tests, each in its own process
test:
    cargo nextest run --workspace --all-targets

# Lint the GitHub Actions workflows and test the cask and release notes scripts
check-ci-setup:
    actionlint
    scripts/test-render-cask.sh
    scripts/test-release-notes.sh

# Format Rust sources
fmt:
    cargo fmt

# Type-check and test extension packages
ext:
    scripts/check-extensions.sh

# Run Knot
run:
    cargo run -p knot-app

# Build a local macOS app bundle
app:
    scripts/build-macos-app.sh

# Build a release macOS app bundle
app-release:
    scripts/build-macos-app.sh --release
