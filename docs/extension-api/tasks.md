# Tasks and folder configuration

`@knot/tasks` runs named commands in terminals. Define tasks in personal
config, or in a workspace root's `.knot/init.js`, through its `tasks` contract.

## Define tasks

Run Task lists the defined tasks and the recent command lines of the
workspace root; typing a line that matches no row runs it at the root
(Cmd+Enter runs it exactly as typed). Rerun Last Task runs the last one again.
A task runs in a terminal tab in the center area, and running it again
restarts that terminal while it is open.

```js
import { tasks } from "@knot/tasks";

const client = await tasks.client();
await client.define({
  label: "Test file",
  command: ({ uri }) => ({ program: "cargo", args: ["test", "--test", uri] }),
  cwd: ({ root }) => root,
  env: { RUST_LOG: "debug", NO_COLOR: null },
});
```

`command` is a shell line or `{ program, args }`; `cwd` is a directory URI,
the context's root by default; `env` is merged over the login-shell
environment and `null` unsets a variable. Each may be a function of the
context: `uri` (the active document), `line` (its caret), `root` (the
workspace root holding it, else the window's first), and `window`.
Disposing the result of `define` removes the task. An optional `folder` URI
restricts the task to contexts under that folder.

## Folder configuration

A trusted workspace root may hold `.knot/init.js`, and only the root itself:
nothing above it is searched. It has the whole editor API, every package's
contract module, and every entitlement, and imports modules under `.knot/` with
personal config's containment rules. `folderConfig.root()` gives its root, so
tasks defined there apply only under it:

```js
import { folderConfig } from "knot";
import { tasks } from "@knot/tasks";

const root = await folderConfig.root();
await (await tasks.client()).define({ label: "build", command: "just build", folder: root });
```

Its other registrations are global while the config is loaded. See
[folder configuration](../architecture/extension-host.md#folder-configuration)
for when it loads and restarts, and what a failure does.
