# Dependency update pass

Source task: patch updates all in one go, then minors/majors one at a time.
Scope: Rust workspace + `scripts/extensions` npm devDeps. Toolchain stays at 1.100.0.

## Outcome

All direct dependencies at the newest version that builds clean under
`just check` on Rust 1.100.0, or an explicit deferral recorded in the roadmap
for anything that doesn't fit.

## Known candidates (verify at execution)

From `cargo update --dry-run --verbose` on 2026-12-07:

- Patch via plain `cargo update`: mac-notification-sys 0.6.15 → 0.6.16
- One at a time: core-foundation 0.9.4 → 0.10.1, generic-array 0.14.7 → 0.14.9
  (transitive — fold into CP1 if `cargo update` takes it), sha2 0.10.9 → 0.11.3,
  notify 8.2.2 → 9.0.0, syn 2.0.119 → 3.0.10, v8 152.2.0 → 158.0.0,
  windows-sys 0.61.2 → 0.101.0
- Pinned trio moves as one (`Cargo.toml`: gpui-component / gpui-kit-assets
  =0.13.0, gpui / gpui_platform =0.3.16) — check upstream for a newer snapshot.
- `cc = "1"` (knot-grammars build dep) and npm `typescript`, `@types/node` —
  check for newer within/above range.
- wry 0.57.4 → 0.58.2 (direct dep, new since CP1; proc-macro-crate 2.0.0 →
  2.0.2 is held by its gtk chain and folds into the wry bump).

Exclusions: Rust toolchain bumps; migrations/shims (none needed — no users yet).

## Checkpoints

### CP1 ✅ — All patches in one go

Done: `mac-notification-sys 0.6.15 → 0.6.16` via plain `cargo update`;
`just check` green. npm had no patches (`@types/node 24 → 26` queued as a major).

- **Implementation context:** root `Cargo.toml` / `Cargo.lock` via plain
  `cargo update`; `scripts/extensions/{package.json,package-lock.json}`
  (via `scripts/check-extensions.sh`) for patch-range npm updates. No source
  changes expected.
- Bump: `cargo update`, plus npm patch updates. Take whatever the manifests
  allow; anything held back becomes a named CP2.x item.
- Validate: `just check`. Commit: one commit.
- **Model:** Sonnet.

### CP2.x — One minor/major per checkpoint, ascending risk

Order: `cc` → generic-array (if still held) → core-foundation → sha2 →
notify → syn → npm majors → gpui trio → wry → v8 (heaviest, full
attempt per agreement; bail out to a roadmap item only if it balloons beyond
one session). windows-sys is deferred to a Windows host (see CP2 deferred).

Status: `cc` ✅ (1.13.0 already newest, no change); generic-array held at
0.14.7 by sha2's pin — folds into the sha2 bump; core-foundation ✅
(0.9.4 → 0.10.1; cocoa keeps 0.9.4 via gpui); sha2 ✅
(0.10 → 0.11, build-script only, no drift); notify ✅
(8.2 → 9.0, no API drift); syn ✅
(2.0 → 3.0, `Signature::unsafety` → `Safety` enum check); npm majors ✅
(typescript 7.0.2 already newest; @types/node 24.19.0 → 26.6.11, extensions green);
gpui trio ✅ (0.13.0 / 0.3.16 already newest, no change).
wry ✅ (0.57.4 → 0.58.2, no drift).
v8 ✅ (152.2.0 → 158.1.0, no drift).
windows-sys ✅ (0.61.2 → 0.101.0 on Windows, no drift; shell command install/uninstall verified).

Each checkpoint:

- **Implementation context:** root `Cargo.toml` `[workspace.dependencies]`
  (plus `crates/knot-grammars/Cargo.toml` for `cc`); mirror the existing
  `workspace = true` version style. Fix API drift at call sites; check
  `docs/architecture.md` boundaries only if the bump crosses subsystems.
- Bump exactly one dependency, adapt code, `just check`, one commit.
- Review gate before the next bump so a bad update never mixes with others.
- **Model:** Sonnet (Opus for v8 only if API drift touches isolate/lifecycle
  invariants).

## Deferred decisions

- windows-sys 0.61 → 0.101 waits for a Windows host: macOS can't compile
  `cfg(windows)` code, cross-target check typechecks only, and CI's Windows
  job doesn't cover the owning `knot` crate. Do it there with compile +
  tests + launch before closing the pass.
- If a bump needs a newer rustc or a design change, it becomes a roadmap
  task instead of blocking the pass.
