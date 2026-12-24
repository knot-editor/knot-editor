# Tasks and folder configuration

`@knot/tasks` runs named commands in terminals. Define tasks in personal
config, or in a workspace root's `.knot/init.js`, through its `tasks` contract.

## Define tasks

Run Task lists the defined tasks and the recent command lines of the
workspace root; typing a line that matches no row runs it at the root
(Cmd+Enter runs it exactly as typed). Rerun Last Task runs the last one again.
A task runs in a terminal tab of the Tasks tool window, whose `+` opens Run
Task, and running it again shows and restarts that terminal while it is open,
wherever it was moved. The Rerun button of an ended task
repeats the same command, without evaluating the task's functions again.

Run Task is ctrl-alt-r. Rerun Last Task is ctrl-r on macOS, except in
terminals, where the shell keeps it, and ctrl-f5 on Windows and Linux. Vim's
normal mode keeps ctrl-r for redo.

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

`command` is a shell line, run by `/bin/sh` or on Windows by `cmd.exe`, or
`{ program, args }`; `cwd` is a directory URI,
the context's root by default; `env` is merged over the login-shell
environment and `null` unsets a variable. Each may be a function of the
context: `uri` (the active document), `line` (its caret), `root` (the
workspace root holding it, else the window's first), and `window`.
Set `location: "editor"` to open the task in the center instead.
Disposing the result of `define` removes the task. An optional `folder` URI
restricts the task to contexts under that folder.

## Folder configuration

A trusted workspace root may hold `.knot/init.js`, and only the root itself:
nothing above it is searched. It has the whole editor API, every package's
contract module, and every entitlement, and imports modules under `.knot/` with
personal config's containment rules.

Commands, key bindings, menu items, and window surfaces it registers appear only
in windows that hold its root, and its languages, completion and paste
providers, and decorations reach only files under it. Themes, icons, settings
definitions, and observers are global, as are providers of package contracts,
so tasks name their root from `folderConfig.root()` to apply only under it:

```js
import { folderConfig } from "knot";
import { tasks } from "@knot/tasks";

const root = await folderConfig.root();
await (await tasks.client()).define({ label: "build", command: "just build", folder: root });
```

See [folder configuration](../architecture/extension-host.md#folder-configuration)
for the full scoping rules, when it loads and restarts, and what a failure does.
