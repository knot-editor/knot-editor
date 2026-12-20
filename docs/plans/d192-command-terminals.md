# D192 — Terminals that run a command

Status: 🚧 in progress (checkpoint 2 ready for review). Source: [roadmap D192](../roadmap.md).
Needed by [D125](d125-tasks.md).

## Outcome

An extension or personal config opens a terminal tab that runs a given program
instead of the login shell. The tab is labelled with the opener's name, shows
the run's state in its icon, and can be run again in place through a reuse key.

## Design

- **API:** `TerminalOptions` gains `command`, `args`, `env`, `name` and `key`,
  plus `append`. `command` is looked up on the `PATH` of the login-shell
  environment that `processes` uses (`inherited_environment`), and `env` is
  merged over it with `null` unsetting, as in `ProcessOptions`. There is no
  shell-line form: the docs show `{ command: "/bin/sh", args: ["-c", line] }`
  and say that `$SHELL` is in that environment.
- **Entitlement:** opening with `command` requires the `process` entitlement,
  because it has the same power as `processes.spawn`. Plain shells stay
  ungated.
- **Native flag:** a session knows it runs a command. Such a session has no
  Restart: the exit overlay shows the status only, and `terminal.restart` does
  not claim it.
- **Reuse key:** `open` with a `key` that matches an open command terminal in
  the same window reuses that tab. Knot kills a still-running process, shows
  and focuses the tab, and starts the new command there. Output is cleared by
  default; `append: true` keeps the old output above a divider. With no match,
  `open` opens a new tab. The key lives on the session and only for as long as
  it does.
- **Label:** an explicit `name` wins over the program's title, as a Rename
  Session name does. With no `name`, the label is the program's file name and
  the title wins.
- **State icon:** the tab icon is `play` while the command runs, `check` in
  `success` color after exit 0, and `circle-x` in `error` color after a
  failure or a signal. It stays until the next run. The bell mark works as
  before.
- **Status line:** a command terminal has no centered overlay. When the
  program ends, Knot appends a bold line to the output: green `exited with code
  0`, red for another code, `terminated by SIGTERM`, or a start failure such as
  a missing program.
- **Layouts** drop command terminals. Splitting a command terminal's pane
  opens a plain shell.

## Exclusions

Exit-status events for extensions (later, with D039/D301), auto-close on exit,
a shell-line option, and an opener-chosen icon.

## Checkpoints

### 1. Run a command in a terminal ✅

`terminals.open` takes `command`, `args`, `env` and `name`, gated by `process`
and run in the login-shell environment. A command terminal has no Restart,
ends with a status line in its output instead of the overlay, is labelled by
`name` or the program, and is left out of layouts. See the API in `knot.d.ts`.

### 2. Exit status line and restart chip for plain shells 🚧

Deliverables: every terminal appends the status line when its program ends; an
ended plain shell shows a small "↻ Restart" chip pinned to the top-right corner
of the terminal; the centered overlay is removed.
Validation: session tests for the appended line; a view test for the chip on
plain shells and none on command terminals.
Review gate: `just check`; end a shell with `exit` and click the chip.
**Model:** Sonnet.

### 3. Reuse key

Deliverables: `key` and `append` on `terminals.open`; a matching command
terminal in the window is reused, its running process killed, its output
cleared or kept above the divider, and its tab shown and focused.
Validation: product tests for reuse within a window, no reuse across windows
or after the tab closes, killing a running process, and clear versus append.
Review gate: `just check`; a Try: command that runs `sleep 5; echo done` with
a key: run it twice quickly, then once with `append`.
**Implementation context:** the session's `restart` carries output with
`replay`; a reuse with a new spec takes the same path, minus the replay when it
clears. The search for a key covers the sessions in the window's workbench, as
the terminal notifications already do in `src/app/product`.
**Model:** Sonnet.

### 4. State icon and docs

Deliverables: the running, success and failure tab icons; native `play` and
`circle-x`; docs in `docs/architecture/terminal.md` and the terminal
decision in `docs/decisions/workbench-and-lifecycle.md`; removal of D192 and
of this plan.
Validation: a product test that the tab icon follows running, exit 0, and
failure, and goes back to running on reuse.
Review gate: `just check`; the checkpoint 2 Try: command plus one that fails
(`sh -c "exit 3"`), checking the icons in the center and in the Terminal tool
window.
**Implementation context:** tab icons render in `src/app/product/render.rs`
next to the bell mark; glyphs are in `src/app/assets.rs` and
`NATIVE_ICONS` in `crates/knot-model/src/icons.rs`. Colors are the
`success` and `error` keys of the theme.
**Model:** Sonnet.
