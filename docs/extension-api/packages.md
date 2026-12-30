# Sharing between packages

Part of the [extension guide](README.md).

## Share a feature with other packages

A package offers a feature to others through a contract defined once in code:
the provider publishes a schema-built contract, a consumer imports it and calls
typed functions that run in the provider's package, and the host validates
every argument and result against the schemas. The contract module is named by
`contract` in the manifest, next to `main`, which it requires. It is pure schema code: it may
import only `"knot/contract"` and its own relative modules, so a consumer can
evaluate it without running the provider.

```ts
// contract.ts, the provider's "contract": "dist/contract.js"
import { defineContract, s } from "knot/contract";
export const greeter = defineContract("greeter", {
  greet: s.fn(s.string(), s.string()),
});

// main.ts, in the providing package.
import { greeter } from "./contract.js";
await greeter.serve({
  async greet(name, context) {
    return `hello ${name}`; // context.window is the caller's window, or null
  },
});

// In another package that lists "@example/greeter" in `requires`.
import { greeter } from "@example/greeter";
const text = await (await greeter.client()).greet("knot");
```

A package that works without the provider lists it in `optional` instead of
`requires`: it loads after the provider when present, and starts whether the
provider is disabled, failed, or denied. Reach its contract with
`await import("@example/greeter")`, never a static import: the promise rejects
`PackageNotInstalled` when the package is not installed. Catch that and the
`ContractNotFound` that `client()` rejects.

A runnable version is in [`contract.js`](../../scripts/extensions/examples/contract.js)
and [`serve.js`](../../scripts/extensions/examples/serve.js). A contract is identified by its package and name, so the author writes only the
name. Types are inferred from the schemas, which accept JSON-shaped values
(`s` in [`knot/contracts.d.ts`](../../crates/knot-host/src/js/knot/contracts.d.ts)). `client()`
binds the latest registration, so a later package, or personal config from
post-init, replaces a provider for everyone and disposing it uncovers the
previous one. A consumer that can do without the provider catches the
`ContractNotFound` of `client()` or of a call, which a held client also throws
once its provider unloads or restarts; look the client up again. A call whose
argument or result breaks a schema rejects `ContractViolation`, and a method
that throws rejects `ProviderFailure`. Call your own package's code directly:
a package cannot call a contract it serves.

### Contracts Knot defines

Knot asks these contracts itself. Any package serves them with `serve`, and
none needs `requires`. Each type is in `knot/languages.d.ts`.

| Served with | Type | Asked | Registrations used |
| --- | --- | --- | --- |
| `completionContract.serve(provider, options?)` | `CompletionProvider` | When editor completion opens, by the user or by typing; `options.triggerCharacters` lists characters that open it at once and ask only the providers that declared them. Items from every registration merge, and a request names its document, which a provider reads through `documents.get`. A provider that answers `incomplete` is asked again as the word grows, and the `signal` of its context aborts a call the editor no longer waits for. | All, oldest first |
| `pasteContract(languageId).serve(provider)` | `PasteProvider` | When native paste runs in that language, to shape the inserted text; a language with none pastes without calling the host. Bundled: the Markdown package turns a URL pasted over selected text into a link. | Latest for the language |

Knot checks each result against the contract's schema, so a provider that
returns a malformed list or a non-string paste fails only its own part.

Bundled packages publish contracts for each other:

| Package | Contract | Methods |
| --- | --- | --- |
| `@knot/search-everywhere` | `workspace` | `files(query)`, `buffers(query)`, `actions(query)`: the rows of that Search Everywhere tab for the caller's window |
| `@knot/bookmarks` | `bookmarks` | Named bookmarks, which `@knot/vim` uses for letter marks in files: `set`, `get`, `remove`, `list` |
| `@knot/tasks` | `tasks` | `define(task)`: a named command run from Run Task; see [tasks](tasks.md) |
| `@knot/projects` | `projects` | `owners(uris)`: the project owning each file (deepest containing root, then most recently opened) as `{ id, name, badge }`, or null |
| `@knot/vcs` | `vcs` | `register(backend)`: a version control backend, below; `changed(...)`, `statusChanged(...)`, `repositoriesChanged(...)`, `busy(...)`, `log(...)`, and `trace(...)`: what a backend reports; `backends()`: the registered IDs |

A version control backend lists `@knot/vcs` in `requires` and passes `register`
its ID and the functions that answer for its repositories, which `@knot/vcs`
calls to draw the change gutter, file status, the current ref, and the Changes
view (see [version control](../architecture/version-control.md)). Every function
is required; [`contract.ts`](../../extensions/@knot/vcs/src/contract.ts)
describes each. Disposing the result withdraws the backend, and it is withdrawn
by itself when its package stops. Registering an ID again replaces the backend
that had it. Call `changed` when baselines may differ, such as after a checkout,
`statusChanged` when only the working tree did, and `repositoriesChanged` when a
repository appeared or went:

```js
import { vcs } from "@knot/vcs";

const client = await vcs.client();
await client.register({
  id: "mine",
  repositories: (root) => [root],
  repositoryOf: (file) => null,
  baseline: ({ repository, file }) => ({ text: "text of the file at the baseline\n" }),
  blame: ({ repository, file }) => null,
  status: (repository) => ({
    files: [{ file: "file:///work/a.txt", status: "modified" }],
    groups: [{ id: "changes", label: "Changes", files: ["file:///work/a.txt"], actions: [] }],
    ref: { label: "main" },
  }),
  discard: ({ repository, path }) => {},
  stage: ({ repository, path, text }) => false,
  unstage: ({ repository, path }) => false,
  commitOptions: (repository) => [],
  commitMessage: ({ repository, options }) => null,
  commit: ({ repository, message, options }) => ({ summary: message }),
  hunkActions: (repository) => [],
  refs: (repository) => ({ head: null, refs: [] }),
  log: ({ repository, count }) => ({ commits: [], cursor: null }),
  commitDetails: ({ repository, commit }) => ({ message: "", parent: null, files: [] }),
  textAt: ({ repository, commit, file }) => null,
});
// Later: await client.changed({ backend: "mine", repository: "file:///work/" });
```

## Identity and lifetime

| Identity | Ownership and validity | Persist? |
| --- | --- | --- |
| Package name | Canonical installed identity, independent of activation | Yes, as a package name |
| Runtime/config lifecycle | Hidden; config phases share their own lifecycle | No |
| Window/view IDs | Opaque live identities in a command capture | No |
| Command target/invocation | Invocation-scoped authority; invocation ID is hidden | No |
| Document ID | Application-allocated; stable across Save As and presentations | Only to refer to a document restored from automatic recovery, which keeps its ID across restart |
| Live window/pane/view target | Exact discoverable product presentation, independent of commands | No |
| Root ID | Window-owned; retained while its normalized URI remains installed | No |
| Buffer proxy | Live shared model, independent of any one presentation | No |
| Registration/subscription | Extension-owned until disposal, resource loss or teardown; IDs hidden | No |
| Contribution set | One set per buffer and extension lifecycle | No |
| View decoration set | One set per editor and extension lifecycle | No |
| Revision/generation | Content/request correlation, not reusable authority | No |
| Tree item ID | Author-defined identity within a provider tree | Provider-defined |

A buffer proxy or URI is not persistent document identity. Command targets expose
no native handles and cannot be reconstructed from saved IDs. Retained explicit
buffers support asynchronous work while live; retained command targets do not
extend the invocation's authority. Lifecycle teardown releases ownership without
requiring the extension to await cleanup or receive a final callback.

## Native contributors

Handler annotation and conversion contracts live in the
[host handler module](../../src/app/extensions/host/handlers.rs) and
[command declarations](../../src/app/commands/declarations.rs). See
[host architecture](../architecture/extension-host.md) and
[commands](../architecture/commands.md) for ownership and routing.
