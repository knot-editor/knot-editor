# D278 — Optional dependencies that are not installed

Status: 🚧 approved, not started. Source: [roadmap D278](../roadmap.md).
Background: [extension host decisions](../decisions/extension-host.md) (optional
dependencies) and [extension host](../architecture/extension-host.md).

## Outcome

A package loads whether or not its optional dependencies are installed. It
reaches an optional dependency's contract module through
`await import("<package>")`, which resolves to the contract module namespace
when the dependency is installed and rejects when it is not. Tests that pick
packages by hand no longer install the optional dependencies of the ones they
load.

## Design

- **`import()` is allowed only for optional dependencies.** The host's dynamic
  import callback accepts a bare specifier listed in the importing package's
  `optional` and rejects everything else as today ("dynamic imports are
  unavailable to extensions"). Relative and required imports stay static, so
  the whole static graph is still validated off the foreground.
- **Installed:** the promise resolves to the dependency's contract module
  namespace. That namespace is the same module instance any other import of the
  contract module in the isolate gets. The contract graph imports only
  `knot/contract` and its own package's non-main modules, so it compiles,
  instantiates, and evaluates synchronously in the callback. A disabled or
  failed provider still surfaces as a `client()` rejection.
- **Not installed:** the promise rejects with
  `optional package <name> is not installed`.
- **Static imports of an optional package are a module-resolution error** that
  tells the author to use `import()`. Type-only imports are erased by
  TypeScript and stay static.
- The module graph tells present optional dependencies apart from required
  ones, so that resolution can reject the static import and accept the dynamic
  one.

## Exclusions

- A dependency installed while its consumer is already running is picked up on
  the consumer's next reload, as with required dependencies.
- `import()` of relative modules, required packages, or `knot`.

## Checkpoints

### 1. 🚧 `import()` of optional dependencies in the host

Deliverables: `ModuleGraph` marks optional dependencies; the dynamic import
callback resolves a present optional dependency's contract module and rejects
an absent one; any other dynamic specifier is still rejected. Static imports of
optional packages keep working in this checkpoint, so bundled packages are
unaffected.

Validation: engine tests in `crates/knot-host/src/engine/tests.rs`. Cover
resolution to the contract namespace, the shared module instance between a
static import of a required package and `import()` of the same contract,
rejection for an absent optional dependency, rejection for non-optional
specifiers, a dynamic import from a nested module of the package, and no
leftover registry entries after a failed compile.

Review gate: `just check`.

**Implementation context:**
- `crates/knot-host/src/module_graph.rs`: add an optional flag to
  `with_dependency` / `PackageModules` (or a `with_optional_dependency`
  sibling), next to `with_absent_optional_dependency`.
- `src/app/extensions/host.rs` (`module_graph` builder, ~line 140): build
  present optional dependencies with the optional flag.
- `crates/knot-host/src/engine/modules.rs`: replace `reject_dynamic_import`
  with a callback that reads `RuntimeLocalState` from the scope slot (as
  `resolve_module_callback` does). It resolves the specifier against
  `registry.dependencies` (optional only) and `registry.absent`, runs
  `compile_module_graph(.., contract = true)`, instantiates it with
  `resolve_module_callback`, evaluates it, and resolves the promise with
  `module.get_module_namespace()`. On failure, roll back with
  `rollback_module_graph`, as `evaluate_fixture_module` does.
- `crates/knot-host/src/engine/capsule.rs:42`: register the new callback.
- `crates/knot-host/src/engine/mod.rs` (~line 540): `absent` already flows
  into the registry; carry the optional flag the same way.

**Model:** Opus. It adds a V8 dynamic-import path that mutates the shared module
registry at run time, with rollback and module-identity invariants.

### 2. Require `import()` for optional dependencies

Deliverables: `resolve_module_specifier` rejects a static import of an optional
package (present or absent) with a message that points to `import()`.
`@knot/projects` and `@knot/search-everywhere` reach `@knot/welcome` through
`await import("@knot/welcome")`. `@knot/vim` reaches `@knot/search-everywhere`
the same way; its `type FileRow` import stays static. Each tolerates the
rejection like it tolerates a `client()` failure today. Test package lists drop
the extra optional packages. The docs describe the new rule.

Validation: a host test that rejects the static import, and a product-level
test that loads a consumer without its optional dependency (for example
`@knot/projects` alone). Existing welcome, projects, and vim tests pass with the
reduced package lists.

Review gate: `just check`; in the running app, disable `@knot/welcome` and
restart. Projects and Search Everywhere still load without errors.

**Implementation context:**
- `crates/knot-host/src/engine/modules.rs` (`resolve_module_specifier`, the
  `registry.dependencies` lookup and the `registry.absent` branch): reject
  optional dependencies.
- `extensions/@knot/projects/src/main.ts`,
  `extensions/@knot/search-everywhere/src/main.ts`,
  `extensions/@knot/vim/src/command-line.ts`; update the guidance comments in
  `extensions/@knot/welcome/src/contract.ts` and
  `extensions/@knot/search-everywhere/src/contract.ts`.
- Test lists: `crates/knot-ext-workbench/tests/workbench/welcome.rs`,
  `crates/knot-ext-workbench/tests/workbench/projects.rs`, and the package
  filters in `crates/knot-ext-vim/tests/vim/vim.rs` and `vim/edit.rs`.
- Docs: `docs/architecture/extension-host.md` (optional dependencies
  paragraph, ~line 53), the "Optional dependencies" entry in
  `docs/decisions/extension-host.md`, and the extension API docs if they
  describe `optional`.

**Model:** Sonnet.
