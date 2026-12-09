# D226 — Optional package dependencies

Status: 🚧 checkpoint 2 ready for review. Source: [roadmap D226](../roadmap.md).
[D061](d061-start-surface.md) checkpoints 4 and 5 depend on it.

## Outcome

A package lists in `optional` the packages it uses only when they are
present. A present optional dependency loads first, as with `requires`, and
the package may import its contract. A disabled, failed, or denied one does
not block the package: the import still resolves and `client()` rejects
`ContractNotFound`, which the package already catches. Vim keeps working,
without file completion or letter marks in files, when Search Everywhere or
Bookmarks is disabled.

## Design

- **Manifest.** A separate `"optional": ["@knot/start"]` list beside
  `requires`, with the same name validation. A name in both lists, or twice in
  one, is a manifest error. Object entries inside `requires` were rejected to
  keep both lists plain strings, as npm keeps `optionalDependencies` beside
  `dependencies`.
- **Startup order.** The dependency plan waits for optional dependencies that
  were discovered, then starts the package whatever their outcome. An optional
  dependency that is not discovered is ignored. Cycle detection counts
  optional edges, so a cycle through one stays an error. The startup report
  adds nothing for a missing optional dependency.
- **Imports.** The module graph adds the contract module of every discovered
  optional dependency, as for `requires`. A contract module imports only
  `"knot/contract"`, so evaluating it is safe while its provider is disabled
  or failed. Bundled sources are always discovered, so every bundled case
  resolves. An installed package that imports an optional dependency which is
  not installed fails to load with a cause naming it: ES modules cannot link
  named imports against a stub. Dynamic `import()` for that case is D278.
- **Restart.** Restart Extension checks only `requires`, and ignores optional
  dependencies.
- **Runtime.** No change: `client()` and calls already reject
  `ContractNotFound` when no provider serves.

## Exclusions

- Dynamic `import()` of an absent optional dependency (D278).
- Wiring D061's section providers: D061 does it.
- `@knot/git` keeps `requires` on `@knot/vcs`.

## Deferred decisions

None.

## Checkpoints

### 1. ✅ `optional` in the manifest, startup, and module graph

Deliverables: the `optional` manifest field with its validation; dependency
planning that orders by discovered optional dependencies without failing on
their outcome; contract imports from discovered optional dependencies; the
load-failure cause for an import of one that is not installed; Restart
Extension ignoring optional dependencies; the JSON schema entry.

Validation: Rust tests for manifest validation (overlap, duplicates, invalid
names), ordering before a present optional dependency, loading after its
failure, denial, or disabling, ignoring an undiscovered one, a cycle through
an optional edge, a consumer importing a disabled provider's contract whose
`client()` rejects `ContractNotFound`, the not-installed import cause, and
restart without the optional dependency loaded.

Completion: `optional` is validated with `requires`, orders and never blocks startup, and
an import of one that is not installed (or has no contract) fails to load with a cause
naming it. Restart already checked only `requires`.

**Implementation context:** `Manifest` and `validate_manifest` in
`crates/knot-model/src/extensions/package.rs`. `DependencyPlan` in
`crates/knot-model/src/extensions/load.rs` (`new`'s missing check,
`execute_with_progress`'s ready and failure checks, `cyclic_components`) and
its tests there. `graph_for_package` in `src/app/extensions/host.rs` adds
optional dependencies through `ModuleGraph::with_dependency`
(`crates/knot-host/src/module_graph.rs`); the not-installed cause mirrors how
an import of a contractless dependency is reported
(`contractless_dependencies`). The restart check is near
`host.rs:1550` ("missing required extension"). Host contract tests mirror
`load_test_contract_package`. Schema: `docs/schemas/knot.schema.json`.

**Model:** Sonnet.

### 2. 🚧 Vim on optional dependencies, and documentation

Deliverables: `@knot/vim` lists `@knot/search-everywhere` and
`@knot/bookmarks` in `optional`. File completion in the command line returns
no rows on `ContractNotFound`, as `bookmarked` does for marks.
Documentation: `optional` in the package guide and the extension host
reference, and the validated choice in the extension contracts decision.
Remove this plan and the roadmap item.

Validation: a Vim TS test that file completion yields nothing when the
contract rejects `ContractNotFound`. An integration test that Vim loads and
`:e` completion works with `@knot/search-everywhere` disabled, returning no
rows.

Review gate: `just check`, then disable `@knot/search-everywhere` and
`@knot/bookmarks` in `extensions.disabled`, restart Knot, check Vim loads
with no startup failure, and type `:e ` and Tab.

**Implementation context:** `extensions/@knot/vim/knot.jsonc`;
`extensions/@knot/vim/src/command-line.ts` (the `workspace.client()` call)
mirroring `bookmarked` in `src/normal.ts`. Vim integration tests live in
`crates/knot-ext-vim/tests/`. Docs: `docs/extension-api/packages.md` (the
contracts section), `docs/architecture/extension-host.md` (package admission,
providers, and restarting), and "No optional dependencies yet" in
`docs/decisions/extension-host.md#extension-contracts`, with its index line
in `docs/decisions.md` if it changes.

**Model:** Sonnet.
