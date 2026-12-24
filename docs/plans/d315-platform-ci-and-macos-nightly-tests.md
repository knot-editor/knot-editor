# Platform-specific PR tests and full macOS nightly tests

Status: 🚧 approved, not started. Roadmap item [D315](../roadmap.md). Updates
[`ci.yml`](../../.github/workflows/ci.yml) and
[`nightly.yml`](../../.github/workflows/nightly.yml) alongside
[development.md](../development.md) and
[platform decisions](../decisions/platform.md).

## Outcome

Pull requests run Knot's fast OS-specific unit tests on macOS and Windows in
addition to the full Ubuntu test suite, catching platform regressions before
merge. macOS nightlies are gated on a full `cargo nextest` run on Apple Silicon,
matching the Windows nightly pipeline so a broken macOS build is never
published.

## Design

- **PR platform tests (`ci.yml`):** Rename the `handler-platforms` job to
  `platforms` (nothing external references the old job ID) and keep its
  `[macos-latest, windows-latest]` matrix, `cargo test --locked` invocations,
  and final `cargo build --locked -p knot-app`. Broaden the test step to run:
  - Existing: `knot-handler-macros`, `knot-process`, `knot-protocol`,
    `knot-terminal`, `knot` lib (`extensions::host::declaration_tests`,
    `app::command_declarations`), and `handler_linking`.
  - Added: `knot-webview`, `knot-cli`, `knot-model` lib (`watch::`,
    `launch_socket::`, `filesystem::`), and `knot` lib (`app::shell_command::`,
    `app::launcher::`).
  The extra `knot` lib filters reuse the library test binary already compiled
  for declaration tests, and `knot-webview`, `knot-cli`, and the selected
  `knot-model` modules add only fast headless unit tests.
- **macOS nightly test gate (`nightly.yml`):** Mirror
  [`nightly-windows.yml`](../../.github/workflows/nightly-windows.yml):
  - Add a `skip_tests` boolean `workflow_dispatch` input (default `false`).
  - Add a separate `tests` job (`needs: decide`,
    `if: needs.decide.outputs.build == 'true' && !inputs.skip_tests`,
    `runs-on: macos-latest`, `timeout-minutes: 60`, `contents: read`). It
    installs `cargo-nextest` via the same pinned `taiki-e/install-action`
    commit, runs `cargo nextest run --locked --workspace --all-targets --profile ci`,
    and uploads `target/nextest/ci/junit.xml` as `junit-macos` (`if: always()`).
  - Gate `release` on `needs: [decide, tests]` with
    `!cancelled() && needs.decide.outputs.build == 'true' && (needs.tests.result == 'success' || needs.tests.result == 'skipped')`.
    `publish-cask` already depends on `release`.
  - Keeping `tests` separate from `release` preserves least-privilege
    permissions (`contents: read` vs `contents: write`), isolates debug test
    artifacts from the release build, and stays symmetric with
    `nightly-windows.yml`.
- **Documentation:** Update [development.md](../development.md) (CI job name
  and scope; macOS nightly test gate and `skip_tests`) and
  [platform decisions](../decisions/platform.md) (both macOS and Windows
  nightlies run the full test suite in their own independent pipelines).

## Exclusions

- Running the full workspace test suite on macOS or Windows on pull requests
  (stays on Ubuntu for PR speed; nightlies own full macOS/Windows runs).
- Adding `knot-model` `files::ignore` / `files::equivalence` to PR platform
  tests or switching the `platforms` job from `cargo test` to `cargo nextest`.
- Extending `scripts/ci-flakes.sh` to aggregate nightly JUnit reports.
- Changing the Windows nightly pipeline or adding Linux nightly releases.

## Release notes

None: workflow and documentation changes do not change the shipped application,
so commits carry no `Release-note:` trailer.

## Deferred decisions

None.

## Checkpoints

### 1. Expand platform-specific PR tests in `ci.yml`

Rename `handler-platforms` to `platforms` in
[`ci.yml`](../../.github/workflows/ci.yml), add the OS-specific `cargo test`
invocations for `knot-webview`, `knot-cli`, `knot-model` (`watch::`,
`launch_socket::`, `filesystem::`), and `knot` lib (`app::shell_command::`,
`app::launcher::`), and update the CI section of
[development.md](../development.md).

- **Model:** Gemini Helium
- **Implementation context:**
  - Modify [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)
    (`handler-platforms` job, lines 74–105): rename job ID to `platforms`,
    update the test step name, and add the seven new `cargo test --locked`
    commands alongside the existing ones. Confirm the `::` module filters match
    only the intended modules (`watch::`, `launch_socket::`, `filesystem::`,
    `app::shell_command::`, `app::launcher::`).
  - Modify [`docs/development.md`](../development.md) (CI summary bullet for
    `handler-platforms`): update job name and list of tested crates/modules;
    drop the stale mention of doc tests.
- **Validation:** Run `just check-ci-setup` (`actionlint`) and run every new
  `cargo test --locked` command locally on macOS to verify each filter selects
  the expected tests (non-zero executed) and passes.
- **Review gate:** Inspect the `ci.yml` diff and local test output (and, once
  pushed to a branch/PR, confirm `platforms (macos-latest)` and
  `platforms (windows-latest)` pass on GitHub Actions).

### 2. Gate macOS nightlies on full `cargo nextest` in `nightly.yml`

Add the `skip_tests` dispatch input and `tests` job to
[`nightly.yml`](../../.github/workflows/nightly.yml) mirroring
[`nightly-windows.yml`](../../.github/workflows/nightly-windows.yml), update
[development.md](../development.md) and
[platform decisions](../decisions/platform.md), and remove this plan and D315
from [roadmap.md](../roadmap.md).

- **Model:** Gemini Helium
- **Implementation context:**
  - Modify [`.github/workflows/nightly.yml`](../../.github/workflows/nightly.yml):
    mirror [`nightly-windows.yml`](../../.github/workflows/nightly-windows.yml)
    lines 11–14 (`skip_tests` input), lines 89–121 (`tests` job, adapted to
    `runs-on: macos-latest`, `timeout-minutes: 60`, artifact name
    `junit-macos`, using the same pinned action SHAs already in `ci.yml` and
    `nightly-windows.yml`), and lines 123–128 (`release` `needs: [decide, tests]`
    and `if:` condition). `publish-cask` needs no change.
  - Modify [`docs/development.md`](../development.md) (Nightly releases
    section): document that `nightly.yml` runs the full macOS test suite before
    packaging, with `skip_tests` for manual runs, and fix the stale `03:00 UTC`
    time if still inaccurate against `cron: "0 21 * * *"`.
  - Modify [`docs/decisions/platform.md`](../decisions/platform.md) (Platform
    and UI section): note that full test suites run in both the macOS and
    Windows nightly pipelines independently.
  - Remove `docs/plans/d315-platform-ci-and-macos-nightly-tests.md` and D315
    from `docs/roadmap.md` (both Next up and Architecture and technical debt).
- **Validation:** Run `just check` (includes `actionlint` and full local macOS
  `cargo nextest run --workspace --all-targets`).
- **Review gate:** Review the `nightly.yml` and doc diffs, then optionally
  verify a manual `workflow_dispatch` run of `nightly.yml` on GitHub Actions
  passes `tests` and uploads `junit-macos` before publishing.
