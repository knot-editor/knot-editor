# Writing extensions for Knot

The [TypeScript declarations](../../crates/knot-host/src/js/knot.d.ts), one file
per domain in `knot/`, are the API version 1 reference for parameters, defaults,
errors, completion, and lifetime rules.
This guide covers setup and common workflows. Knot runs JavaScript; TypeScript
is the recommended authoring language and compiles before installation.

## Topics

- [Commands, keys, and menus](commands-and-keys.md): register commands, bind keys and modal contexts, compose commands, add menu items.
- [Tool windows, prompts, and status](ui.md): tool windows and trees, transient prompts, editor bars, status items, notices.
- [Languages, themes, and icons](languages-and-themes.md): register languages, themes and color keys, icons.
- [Settings](settings.md): read and write settings.
- [Tasks and folder configuration](tasks.md): define tasks in config and run them in terminals; `.knot/init.js` per workspace root.
- [Sharing between packages](packages.md): contracts (including the ones Knot asks), identity and lifetime, native contributors.
- [Application state, files, and storage](application.md): inspect and change the application, read and change files, cleanup and failures, durable storage, document captures, project sessions.

## Package and check your code

Install a directory containing `knot.jsonc` and its built `.js`/`.mjs` sources or
data files under the platform's local application-data `Knot/extensions` root. For example:

```json
{
  "name": "@example/tools",
  "apiVersion": 1,
  "version": "1.0.0",
  "main": "dist/main.js"
}
```

Use the [manifest schema](../schemas/knot.schema.json) for tooling and the
[bundled packages](../../extensions/@knot/) for directory layout. The host
accepts API version 1 before evaluation; package version and dependency ordering
are separate. Static relative imports stay inside captured package sources;
dynamic imports reject. Startup diagnostics report rejected or failed packages
while independent packages continue.

### Contribute without code

`contributes` declares color keys, icons, languages, themes, and keymap presets
as data. A package that needs nothing else omits `main` and runs no JavaScript:

```jsonc
{
  "name": "@example/language-foo",
  "apiVersion": 1,
  "version": "1.0.0",
  "contributes": {
    "colors": [
      { "key": "icon.foo", "description": "The foo file icon",
        "defaults": { "dark": "#5aa0e6", "light": "#3178c6" } },
    ],
    "icons": { "file.foo": { "lucide": "file-code", "color": "icon.foo" } },
    "languages": [
      { "id": "foo", "name": "Foo", "grammar": "rust", "fileExtensions": ["foo"],
        "queries": { "highlights": "queries/highlights.scm" } },
    ],
    "themes": ["themes/ember.jsonc"],
    "keymapPresets": ["presets/mine.jsonc"],
  },
}
```

Paths are relative to the package and stay inside it. See
[languages](languages-and-themes.md#declare-a-language),
[themes](languages-and-themes.md#register-a-theme-and-define-colors), and
[keymap presets](commands-and-keys.md#keymap-presets) for the files. Knot
registers the contributions before it runs `main`, which may be present too,
and a mistake in any of them fails the package with the entry or file named in
the startup report. `contract` and `entitlements` need `main`. After editing a
file, run **Developer: Restart Extension…** to load it again.

### Entitlements and personal config

A package that needs a capability beyond the editor API lists it in
`"entitlements"`; `"process"` lets the package
[run programs](application.md#run-programs), and `"network"` lets its web views
load remote content. When Knot starts and an installed package has an entitlement the user
has not decided on, because the package is new or an update added it, Knot asks
before loading any package. A package the user denied does not load, and its
startup report entry says why. Entitlements are consent, not a sandbox: a
package runs with the whole public API. Bundled packages declare them the same
way, and shipping in Knot grants them.

Personal config has no manifest. Its optional `pre-init.js` and `post-init.js`
entries share one lifecycle around installed-package startup; config failure
stops product startup. `pre-init.js` can keep any package, bundled ones
included, from loading through the
[`extensions.disabled`](../settings.md#extensions) setting:
`settings.set("extensions.disabled", ["@knot/vim"])`. Directory selection and loading are described in
[host startup](../architecture/extension-host.md#package-admission-and-startup).

Run `scripts/check-extensions.sh` with Node/npm to check declarations and every
TypeScript package with the lockfile-pinned compiler, then run package tests. The
[checked examples](../../scripts/extensions/examples/) cover commands, providers,
cleanup, errors, and keybindings. This check runs in CI; Rust/V8 tests separately
validate runtime behavior.

## Write and test in TypeScript

A TypeScript package keeps `src/*.ts`, `test/*.test.ts`, and a `tsconfig.json`
beside its manifest; Knot loads only the emitted `dist/` modules, one per source
file. The bundled [project registry](../../extensions/@knot/projects/) shows the layout.
In this repository, packages extend the shared
[base configuration](../../scripts/extensions/tsconfig.base.json), which sees only
ES2022 and the `knot` declarations. Import sibling modules by their emitted
name, such as `./model.js`. `npm --prefix scripts/extensions run build <dir>`
emits one package's `dist/`; Cargo builds bundled packages itself.

`console.debug`, `log`, `info`, `warn`, and `error` write to the
[application log](../development.md#application-log) at the matching level (`log`
is `info`), with the target `knot::extension` and the package name as a
`package` field (`personal-config` for your config). Run Knot's **Open Log**
command to read them, or start Knot from a terminal to see them on standard
error. Use them to inspect events while writing a package.

Node's timer globals work as in Node: `setTimeout`, `setInterval`,
`setImmediate`, their `clear*` counterparts, and `Timeout.refresh()`, which
suits debouncing. Each callback runs as its own turn behind work already queued,
so a delay is a minimum, and unloading the package cancels its timers. Package
tests get Node's own timers, which `mock.timers` drives, though its mocked
timeouts ignore `refresh()`.

## Release handles

Every registration, subscription, and handle the API returns is
`AsyncDisposable`: release it with `await handle[Symbol.asyncDispose]()`, or
bind it with `await using` so it is released when the scope exits, even when the
body throws:

```ts
await using group = await editor.beginUndoGroup();
await buffer.applyEdits([{ range, text: "" }], { ifRevision: revision });
// the group is released here
```

There is no `dispose()` method. Releasing twice is safe; calls share one
promise. If the release itself fails at scope exit, the failure is thrown after
the body. When the body threw as well, both arrive as one `SuppressedError`
whose `error` is the release failure and whose `suppressed` is the body's
error, so catch around the scope and check both. `await using` accepts `null`
and `undefined`, so an optional handle needs no guard.

Handles that outlive a scope, such as registrations made in `start()`, need no
release: the package's lifecycle ends them. Release one early only to stop it
before that.

Keep policy in plain functions over plain data and keep mutable state out of
module scope: export `start()` to create state and register contributions, and
make `main.ts` only `await start()`. Tests then exercise policy directly and run
whole flows from a fresh start.

`npm --prefix scripts/extensions test` compiles every package's sources and tests
and runs them with `node:test`. Under test, `"knot"` resolves to an
[in-memory host](../../scripts/extensions/testing/host.ts) typed against the
declarations, and tests import its controls from `"knot/testing"`: arrange
windows, documents, and records; queue prompt answers; run commands and emit
application events; make the next call to an operation fail with a host error;
and inspect records, captures, messages, and views. Each test file runs in its
own process; call `reset()` before each test. Seeding or removing a file tells
no watcher: report changes with `notifyWatchers`.

The fake holds state and records calls. It computes nothing that native code
computes: a buffer returns only its whole text, a blank query is the only one
that matches, and edits, editor handles, searches, diffs, and restored sessions
throw `not faked`, as does anything else it lacks. It does not reproduce host
validation, scheduling, or durability either. When a test needs any of that,
don't extend the fake:

1. Skip the test if a native test already covers the behavior.
2. Otherwise test the policy as a plain function in a module that doesn't
   import `"knot"`.
3. Otherwise write a headless product test in the package's `knot-ext-*` crate.
