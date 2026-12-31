# Extension host decisions

The JavaScript runtime, package admission, authoring, editor handles,
observation, and extension storage. The [decisions index](../decisions.md) lists
every topic, and the [documentation guide](../README.md#decisions) sets the
entry rules.

## Extension runtime

Run JavaScript on direct V8 behind Knot-owned protocols that keep editor models
free of runtime machinery. Persistent isolates preserve author state, and a
bounded worker pool fixes thread cost as extension count grows. Locked turns let
an isolate move between workers without a Knot-owned unsafe mobility wrapper.
Tasks of one isolate run serially, as in Node, and yield at an `await`, so a
parked command never blocks the package while pool capacity is preserved. Forced interruption is fatal to the lifecycle, giving cleanup a
definite boundary, and teardown releases foreground resources even when
JavaScript cannot run cleanup. An awaitable inbox avoids periodic wake loops and
per-extension transport threads.

Interleaving at awaits replaced running one root to completion, which let a
command awaiting a picker freeze its package's listeners and providers and
deadlock on its own timer. Attribution of a host request to a command follows
the continuation on V8's continuation-preserved data, as `AsyncLocalStorage`
does, rather than a global stack of the running command, so a listener
that runs while a command is parked never borrows its authority. Commands
overlap, even within a package, and a package whose commands must not (Vim's
keys) takes turns itself; a per-package command queue was rejected because it
would keep the freeze for the one case that needs it least. Typing order
stays with the foreground key hold, which waits for a command's completion.

Immutable external UTF-16 snapshots serve V8 without changing the UTF-8 core. A
prototype V8 149/deno_core benchmark on Apple M1 Pro/macOS release builds
measured 10 MiB Unicode marshaling at p50 36.0 ms versus 10.6 ms for cold
external UTF-16 and 321 µs cached. A whole-document UTF-16 boundary-table
adapter exceeded the 32 MiB isolate heap cap of the time. This supports
revision- and range-scoped snapshots and caching, not a public byte-array API.

Each isolate's heap is capped at 128 MiB. The cap reserves nothing; it only
stops a runaway package before it hurts the editor, and its failure is
contained to that package. 32 MiB was too tight: a search results tab of
10,000 lines, about 11 MiB of results and rendering plus the previous results
still alive, killed the search package. Failed V8 boundary allocations
distinguish isolate termination from a single refused payload because V8 returns
`None` both when an isolate hits its heap cap and when one string exceeds V8's
length limit: treating every `None` as fatal would kill a healthy package on one
oversized response, while unwrapping would panic the worker and misreport heap
exhaustion.

Immutable captured module graphs separate filesystem discovery from execution
and keep useful source locations without granting cross-package imports.
Private native dispatch handles stop author globals from fabricating callback
context. Typed field decoding avoids JSON conversion hooks, diagnostic-string
protocols, and silent numeric precision loss.

Idle isolates rarely collect garbage on their own, which is why the worker sends
a low-memory notification after startup and long turns. On Apple M1 Pro/macOS
release builds with V8 152.2, a package that allocated about 8 MiB at startup
kept 14 MiB resident and 9.3 MiB of dead heap without it, and 1.6 MiB resident
with it; the bundled packages' heap fell from 12.6 to 7.6 MiB, at about 0.5 ms
per package on the worker. Tuning the young generation was rejected: V8 clamps
it to a minimum, so an empty package stayed at 0.75 MiB of heap, and limits below
3 MiB slowed a bursty startup by about 2 ms.

The fixed idle cost stays: an empty package costs about 1.2 MiB resident, of
which a bare isolate and context are about 1.05 MiB. A startup snapshot could
skip only the bootstrap's 0.15 MiB and 0.75 ms.

References: [extension host](../architecture/extension-host.md#runtime-and-scheduler-flow)
and [transport](../architecture/extension-host.md#handler-declarations-and-transport).

## Extension timers

Node-compatible timers live in a host-owned table per lifecycle, and the host
waits through a `TimerDriver` rather than sleeping itself. The host then owns
the IDs, armed waits, clearing, refreshing, and expiry roots, so teardown
cancels every wait and a cleared timer whose expiry is already queued cannot
run; JavaScript keeps only callbacks. A driver is required in the pool
configuration and only sleeps and calls back, which keeps the host free of
threads and lets every test layer own the clock: the application waits on
gpui's background executor, whose virtual clock `#[gpui::test]` advances, and
host and pool tests advance a manual driver.

Rejected: an optional driver with a thread-sleep default, because a production
misconfiguration would silently keep sleeping threads and tests would have to
wait on real time; and a JavaScript-side scheduler over a host sleep call,
because cancellation and lifecycle cleanup would still depend on JavaScript
running after teardown and would add no semantics the host cannot own.

Reference: [extension host](../architecture/extension-host.md#runtime-and-scheduler-flow).

## Handler declarations

Annotated async handlers keep argument, result, and error types paired at their
definition, and generated adapters avoid parallel registration and transport
tables. Explicit error codes survive Rust renames. Short foreground requests run
in the dispatch turn rather than on the executor, to preserve the order of key
commands and typed text.

The Rust argument structs are the source of an operation's shape: its decoder
and the TypeScript type of its internal call are derived from them. Generating
from `knot.d.ts` was rejected because it can't express integer ranges and isn't
one-to-one with operations; it stays handwritten, since it holds the
documentation, generics, and branded types. A neutral IDL would be a third
language that the Rust types still have to mirror. Rust alone validates, because
a second validator in the facade would drift and word its errors differently.

Decoding reads fields as ordinary properties, so an author's getter runs:
rejecting getters would cost a descriptor lookup per field.

The answers of picker, input, and tree callbacks use the same derived structs as
arguments, and share types such as rows and actions with them. A tree answer
decodes straight into its Rust type, because it can hold thousands of rows; the
others travel as JSON text.

The results of contract methods are checked only against the contract's schema,
which packages define at run time, so no Rust struct can describe them. Command
outcomes and listener events are built by the facade or by Rust rather than by
authors, and keep one hand-written conversion per type.

`knot-host` tests its engine against
[fixture operations](../../crates/knot-host/src/engine/tests/operations.rs) with
the real wire names. Moving the real declarations into `knot-protocol` was
rejected because it would drag model types down with them. Fixtures can drift
from the real handlers, so the generated types check the facade against the real
arguments, and the product tests run the real handlers on V8.

The linked registry is global. Injecting it would touch every pool constructor,
and `inventory` would still fill it.

References: [extension host](../architecture/extension-host.md#handler-declarations-and-transport)
and [commands](../architecture/commands.md).

## Installed extension directories

Installed packages are inspectable directories of built JavaScript and a JSONC
manifest, and package management stays outside the editor. Dependencies order
startup but grant no module access across isolates, and a global command
namespace keeps invocation independent of packaging. An explicit API version,
separate from the package version, is checked before evaluation. A rejected
package keeps its identity so it cannot conceal duplicates or appear as a
missing dependency.

Reference: [extension host](../architecture/extension-host.md#package-admission-and-startup).

## Declarative contributions

Languages, themes, keymap presets, icons, and color keys are data, so a manifest
can declare them and Knot registers them natively. Registering them from
JavaScript cost an isolate per package, 23 of the 44 bundled ones at startup, to
hand over constants. A package with only data runs none.

The manifest points at files rather than embedding queries and themes, which
keeps upstream `.scm` files close to their source and editable without a build.
A query may list several files, joined in order, because languages of one family
share fragments; extracting them from TypeScript at build time was rejected
because installed packages would then need that build too.

Contributions stay a second way into the same registries, not a replacement for
the API: personal config and derived definitions still need code. Views are
excluded, because a declared shell with a provider bound later would split one
view's lifecycle between the manifest and JavaScript. Commands, key bindings,
menus, and settings are deferred with lazy activation (D317), since their
handlers still need JavaScript.

Reference: [extension host](../architecture/extension-host.md#declarative-contributions).

## Bundled extension packages

Bundled packages compile into the binary rather than installing beside it or
copying into user data, so sources stay in the repository, work identically in
development and release without packaging steps, and cannot drift from the
shipped binary. The reserved `@knot` scope makes bundled identity structural
rather than a precedence rule: no installed directory can claim it. Bundled
packages follow the installed packages' rules, so a failing one fails only its
dependents.

Reference: [extension host](../architecture/extension-host.md#package-admission-and-startup).

## Extension authoring and tests

Bundled packages are full TypeScript compiled per file without a bundler, so the
runtime loads ordinary modules and stack traces need no source maps. Compiling
in `build.rs` makes Node and npm a build requirement; that was preferred over
committing generated `dist/`, a Rust TypeScript compiler dependency, or
restricting authors to type-erasable syntax. `build.rs` verifies the installed
toolchain read-only rather than running `npm ci`, keeping Cargo builds from
mutating the source checkout or touching the network; `just` and CI install the
pinned toolchain explicitly. Group crates compile all of their packages in one
`tsc -b` solution pass over generated wrapper configs in `OUT_DIR` using the
native TypeScript 7 binary directly (falling back to the Node launcher), which
keeps the checkout clean and avoids per-package Node startup overhead.
Installed packages still take built JavaScript, so TypeScript stays authoring
tooling rather than a runtime.

Policy is tested under `node:test` against an in-memory `knot` host rather than
only through product tests, which need a shell, V8 pool, and SQLite for every
policy case. Resolving the `knot` specifier to the fake keeps extension code free
of dependency injection, typing it against the declarations makes API drift a
check failure, and `not faked` failures keep its surface demand-driven.

The fake holds state and records calls, and never computes what native code
computes. Faking text edits, matching, editor handles, and session restore was
rejected: it is a second implementation to maintain, and its tests pass when it
and the product disagree. The cases that need those run as headless product
tests, which cost little: Find's average 0.11 s each, and moving every such
case left the Rust suite's wall time within run-to-run variation. Running all
TypeScript tests inside the product was rejected, since policy that only reads
state and prompts needs none of it.

Package behavior cases run in a window without a native window, with the same
key router, native commands, and ordered key delivery as a window. A window's drawing had
been most of a case's cost: on Apple M1 Pro debug builds, 364 Vim cases took
94 s in a window and 1.7 s headless. A fake host that stubs native commands was
rejected, because the cases exist to exercise them.

The Vim cases run on an inline fixture language rather than the bundled
language packages, so a language package edit does not rerun them; native
language behavior is tested in `knot-ext-languages`. Each domain group crate
tests its own packages without depending on another `knot-ext-*` crate, and
cross-domain package integration tests live in `knot-app`, which already links
all four group crates; editing one domain therefore rebuilds and retests only
that crate and `knot-app`. Consecutive cases reuse
one editor, reset at each owning layer (buffer, document baseline, editor
state, the package's own state) rather than by replacing the text, which
would carry undo history, anchors, dirty state, and stale view rows into the
next case. On Apple Silicon debug builds the fixture took the suite from
3.6 s to 1.1 s; reuse cut summed per-topic time from 3.7 s to 2.9 s, but not
the parallel wall time, which is CPU-bound.

Product tests are made cheap one at a time, not by sharing a started product
across tests. Sharing would need a reset at every layer (documents, windows,
sessions, stores, package state) and would fight nextest's process per test
and gpui's per-test contexts; only the table-driven suites reuse a product,
within one test. The language cases are therefore one test for all topics:
startup is most of its 3.4 s, and a test per topic would repeat it in each
nextest process. The costs that mattered were found by profiling: drawing
test windows, then waits that spun a core, then, once those were gone, the
operating system file watch, whose start blocks about 100 ms on macOS and
queues across parallel processes. Test file providers therefore report no
file events unless a test asks. Starting only the packages a test uses
halved a trivial test, and the language tables share one product because
compiling the queries at startup cost more than all their cases. On Apple
Silicon debug builds the workspace went from 13.4 s to 7.2–7.7 s wall and
from about 130 s to 73 s summed per-test time; no test took over 1.6 s afterwards.
`scripts/test-timings.py` reproduces the per-test log and totals.

Tests never let a real clock move what they observe. gpui's test executor
jumps its clock to the next timer whenever the foreground is idle and a
blocking wait has not woken, so a debounce fired or not depending on whether a
real thread answered first, and CI's slower runners lost that race. Every
product therefore allows parking, which makes `block_until` wait for real
wakeups, and the clock moves only through `test_support::advance`, a fixed
amount followed by a settle. Draining timers while settling was rejected:
recurring timers (caret blink, notification frames) have no horizon, and a test
could no longer observe the state before a timeout. Waiting stays opt-in
(`wait_until`) for events from real threads, and driver actions settle by
default so a forgotten wait cannot pass on a fast machine only.

Tests never change their own process environment: `set_var` is undefined
behavior under multi-threaded `cargo test`, which the platform CI jobs run.
Extension processes take theirs from the application's process environment
global, so the driver installs one isolated from the machine's git, and a test
of what a child inherits from Knot runs itself again as a child process.

References: [extension guide](../extension-api/README.md#write-and-test-in-typescript)
and [development](../development.md).

## Editor handles

A long-lived editor handle binds to the exact tab presentation rather than to a
command capture or the editor entity, because a mode must never act on a
replacement tab, and tab moves keep the entity alive while changing where it is
shown. Dropping stale handles on each observation refresh avoids a second
ownership catalog or per-tab close hook. Handles travel as the same authority
integer as command captures, so the editor operations stay one set.

Selection notifications coalesce to one pending turn per handle and carry the
selection as of when the listener turn starts, read by the acknowledgement the
turn already makes, so the payload costs no request. A payload of the old
selection or the cause was rejected because no consumer asked for it, but every
listener pulled the current selection first, and that read was a host round trip
on every key. A queue would let a slow listener grow unbounded work, while the
current selection is always correct.
Acknowledging when the listener turn starts keeps a long listener from losing a
change that arrives during it. On Apple M1 Pro/macOS release builds under the
gpui test dispatcher, a caret change reached a listener that read the selection
and set a key context in p50 305 µs, p99 415 µs over 1,000 changes, the same
order as a key-bound command awaiting `setSelection`; ten changes in separate
foreground updates cost one listener run in each of 200 bursts.

A key costs foreground requests, each a turn on an extension worker, so a
motion reads what it needs in one request: a selection read can carry the lines
around the caret, and a line span is one read, rather than a generic batching
or pipelining API that every call site would have to compose. Display cells,
tab expansion, and folds stay native queries, because reimplementing their
measure in JavaScript would duplicate it. Building the host glue and transport
crates optimized in debug cut a headless Vim case's turns modestly (the Vim
suite 1.37 s to 1.27 s); adding `v8`, `serde`, and `serde_json` gave the same
speedup for a 35 s longer clean rebuild, so they stay unoptimized.

Undo groups are opened and closed rather than scoped to a callback, because a
mode's change can span extension commands and native typing, which no
callback can span. The group lives in buffer history, so native typing joins it
without a hook. Groups, caret styles, and key contexts are lifecycle-owned, so a
stuck or unloaded extension cannot leave history unbreakable or a mode's look
behind; a scoped setting for the caret was rejected because it would be a
settings write per view on every mode change. One group per buffer with no
nesting, because nothing needs a counter. Undo ends a group rather than
rejecting, so Undo stays usable while a mode is in a bad state.

Marks are native zero-width anchored ranges rather than offsets an extension
remaps, because remapping from asynchronous change events would lag typing,
while the store already repairs positions synchronously in each commit. Names,
persistence, and bookmark lists stay in extensions.

The handle's vertical unit is the screen row, with queries between rows and
buffer positions, rather than a native move-to-screen command, so `H`, `M`, `L`,
and the scrolls are extension code and a Helix mode composes the same queries.
The first design returned only the line; scrolling through one wrapped line
needed the column.

References: [commands](../architecture/commands.md#extension-execution) and
[extension host](../architecture/extension-host.md#editor-handle-notifications).

## Extension entitlements

Entitlements are user consent, not a sandbox: a granted package runs with
the whole public API, files included, and the decision record says a denied
or undecided package simply does not load. A sandbox without a boundary was
rejected, and so were per-program allow lists: anything that can run `git`
can run `sh -c`, so a list would be theater. Entitlements stay coarse for
the same reason, and `network` arrives with `fetch` (D222).

Startup asks after pre-init and before loading any installed package, so a
package that pre-init disables is never asked about. Denial means not loaded: there is no runtime denied state and no
`EntitlementDenied` code, because every loaded package holds what it
declared; a gated call from a package that did not declare the entitlement
rejects `EntitlementNotDeclared`, which signals an author bug.

Grant management stays native: a JavaScript API that edits grants would
itself need a privileged entitlement. Process output is text-only, pulled at
the listener's pace so a slow consumer stalls the child instead of growing
memory; byte streams wait for a consumer. The inherited environment is
resolved once from the user's login shell, falling back to Knot's own,
because a Finder launch lacks the shell setup that finds Homebrew's tools.

Reference: [extension host](../architecture/extension-host.md#extension-entitlements).

## Extension restart

Restart Extension is the minimal escape hatch for a stuck turn without adopting
timeout or quota policy (D019). It reuses terminating unload and shared cleanup
rather than a restart-specific path. Dependents keep running because packages
share only the global command namespace. Personal config is excluded;
restarting Knot is its recovery.

Reference: [extension host](../architecture/extension-host.md#restarting-a-package).

## Personal configuration

One manifest-free config directory holds optional pre-init and post-init modules
sharing state, preferring an existing XDG location so users have one unambiguous
source root across platforms. Config failure is fatal to startup, because a
partially applied personal setup would behave unpredictably, while
installed-package failures stay independent.

Pre-init disables a package by writing the native `extensions.disabled`
setting rather than calling a pre-init-only API: settings already accept
values before packages start, so this adds no API surface and no phase-gated
call. The list applies at startup and Restart Extension; there is no live
unload.

References: [extension host](../architecture/extension-host.md#package-admission-and-startup)
and [product launch](../architecture/workbench-and-lifecycle.md#product-application-launch).

## Folder configuration and tasks

A workspace root configures itself in JavaScript, in `.knot/init.js` with the
whole editor API, rather than in a declarative file: tasks need functions of
the editor's context, so a `${var}` syntax would be a second, weaker language.
It loads only at roots, without walking upward, and only when trusted, because
it runs with every entitlement; trust is the consent. One lifecycle serves
every window that holds a root, so two windows never run the same config twice.
`.knot/settings.json` stays declarative and separate.

Tasks are a bundled package on a contract, with no native task model, so
config defines them with the same public API as any package. Knot does not
scope them: a task names its `folder`, taken from `folderConfig.root()`.

Knot scopes what a config registers to its root, rather than letting the config
opt in, because a config that forgets to would change every other window. The
scope is kept per lifecycle and applied where registries are read, so no
registration can omit or remove it. Lifecycles stay one per root rather than
per window, since window scope only needs filtering. Package-contract providers
stay global because their calls carry no resource to filter by.

References: [extension host](../architecture/extension-host.md#folder-configuration)
and [tasks](../extension-api/tasks.md).

## Extension contracts

A package reuses another's feature through a contract defined once in code:
the provider serves it, a consumer imports the provider as a module and calls
typed functions that run in the provider's isolate, and the host validates
every argument and result. Commands return no data and shared modules would run
provider code in the consumer, so neither fits. Untyped named providers with a
JSON shape each consumer redeclares were rejected because nothing checks either
side, and `@knot/vcs` and its backends are large enough for that to
cause mistakes.

- **Schema builder of our own, not a library.** The descriptor must be plain
  data the Rust validator reads, and contract modules are evaluated in every
  consumer's isolate, so they stay small. Zod schemas are closures, so a
  converter and a JSON Schema validator in Rust would be needed, and the
  library would load in each consumer. TypeBox, which builds serializable
  JSON Schema, was the closest alternative; we keep our own for the
  safe-integer, strict-object, error-path, and `validateJsonValue` semantics.
  The vocabulary stays tiny: no refinements, transforms, or coercion, which
  make no sense across an isolate. The descriptor being plain JSON keeps a
  later switch cheap.
- **Contracts import from a narrow `"knot/contract"`.** Importing `"knot"`
  would let a contract module call the whole API at module scope inside the
  consumer, so "no provider code runs in the consumer" would hold only by
  convention. The narrow specifier makes it structural.
- **Identity is the owning package plus a short name.** The host qualifies the
  name with the package the contract module resolved from, not with whoever
  serves it, so names cannot collide or be claimed across packages.
- **Validation is host-side, in Rust, against both schemas, compiled once.**
  Validating only the provider's schema left a stale consumer unchecked, and
  validating in JavaScript meant two implementations. One compiled walk over an
  already-parsed value costs little next to the cross-isolate hop; equal
  descriptors, compared once at lookup, skip the second pass. There is no
  contract version or hash: a mismatch fails per call with a path-ful error,
  not at load, so most revision differences keep working.
- **Several registrations: the latest wins.** Any package may serve a
  contract, so personal config overrides a bundled provider and disposal falls
  back to the previous one. A `declare`
  single-or-multiple step was rejected for the same reason: a second
  registration must still be accepted.
- **Functions cross as handles the host brokers, not as JSON.** Config and
  packages need to hand a provider code, such as a task's command computed
  from the context, and a registration it can later withdraw. Each function
  becomes a hidden registration in the sender's lifecycle, so teardown,
  validation, and routing are the ones calls already have; a handle is callable
  only by lifecycles the host sent it to, so guessing one gets nothing. A
  callback outlives its call and is released only with its lifecycle, because
  nothing tells the sender when a receiver drops one; senders are few and
  long-lived, so this was preferred to release tracking.
- **The host disposes a disposable whose last holder ended.** A provider cannot
  see its callers' lifecycles, so leaving this to packages would keep, for
  example, the tasks of a folder configuration after every reload.
- **Knot-defined contracts native code interprets** (completion, paste) keep
  native aggregation and failure isolation instead of `client()` semantics,
  since Knot is the consumer. Paste is a memoized per-language factory so a
  paste allocates nothing.
- **Optional dependencies are a separate `optional` list.** Object entries
  inside `requires` were rejected to keep both lists plain strings, as npm keeps
  `optionalDependencies` beside `dependencies`. A present optional dependency
  loads first, and its contract module (which imports only `knot/contract`)
  resolves while its provider is disabled or failed, so a tolerant consumer
  catches the `client()` rejection. ES modules cannot link named imports
  against a stub, so a package reaches an optional dependency's contract only
  through `import()`, which rejects when it is not installed; a static import
  is a resolution error.
- **No subscriptions, callbacks, or handles cross a contract.** Tasks
  interleave at awaits, so a call needs no refusal for a provider waiting on
  the caller; only a call to the caller's own package is rejected, since its
  code is reachable directly. Streaming designs later if a package needs it.

Reference: [extension host](../architecture/extension-host.md#providers).

## Application observation

Atomic registration, initial snapshot, and watermark prevent gaps. Metadata is
compared at committed transitions rather than kept in a second catalog or
exposed as text-edit payloads. Listeners run on the existing FIFO roots, so
commits never await them; ordinary editor observation needs no replay,
acknowledgement, or recovery log, accepting that a query may see newer state
than its event.

Reference: [extension host](../architecture/extension-host.md#application-observation).

## Extension record storage

One SQLite database per canonical package identity, plus one for config, so
ownership survives reloads and installation-path changes and an extension can
never reach another's records. Synchronous calls on the existing background
executor avoid a dedicated storage service, and FULL synchronization makes an
acknowledged write committed. One JSON record is the atomic unit, and extensions
own their value schemas.

Quit drains admitted work before calling gpui's quit, because its shutdown
hook's short foreground wait cannot guarantee accepted writes land.

Reference: [extension host](../architecture/extension-host.md#extension-record-storage).
