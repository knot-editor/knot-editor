# Program status and progress on terminal tabs (D306)

Status: 🚧 in progress. Source: D306 in the [roadmap](../roadmap.md).
Current behavior: [terminal](../architecture/terminal.md).

## Outcome

A terminal tab shows whether its program is working, waiting for the user,
finished, or failed, with a percentage when there is one. When that happens in
a tab that is not shown, a notice says so. A terminal that runs a command,
tasks included, raises the same notice when its program ends, even if the
program reports nothing.

## Design

**Sources.** libghostty 1.0.1 already parses OSC 7501 (program status) and
OSC 9;4 (progress). Registering the OSC 7501 callback also makes it answer the
support query, which is what turns Claude Code's reports on.

**Records.** The model keeps one record per OSC 7501 ID, following the
[specification](https://www.superlogical.com/rex/docs/build/program-status):
a report replaces its record, `clear` removes a record and those beneath it,
and 256 records are kept, dropping the least recently updated. OSC 9;4
progress is held apart and only used while there are no records other than seen
results, so an old result does not hide a later program's progress.

**Summary.** A terminal shows one state, the most urgent of its records:
blocked, error, working, done. Idle shows nothing. The percentage is that of
the record shown.

**The tab.** One icon slot, shared with the run icon of command terminals:

- working: the spinner, then `42%` when known;
- blocked: `circle-alert` in `notification.warning`, for as long as it lasts;
- done: `check` in `success`, until the tab is shown;
- error: `circle-x` in `error`, until the tab is shown;
- paused (OSC 9;4 only): a still `pause`, with the percentage.

A command terminal shows its program's status while it runs, else `play`; once
it ends, the result of the run, as today. The tooltip lists the records'
titles and messages below the label, without invisible formatting characters.

**Unseen results.** Done and error count only until the tab is shown, by the
rule bells follow; a result reported in a shown tab leaves no mark. A seen
result leaves the summary, so an old error does not hide a working record.

**Stripe buttons.** A hidden tool window gets a dot: error, then warning for
blocked, then info for done or a bell. A badge set by its package wins. The
warning dot is a new `ToolBadge`, also accepted by `setBadge`.

**Stale states.** Working, blocked, and idle, and OSC 9;4 progress, are cleared
when:

- a shell prompt starts (OSC 133), if the shell reports it;
- the process ends or restarts (restart clears everything);
- output goes quiet and the terminal's foreground process group is no longer
  the one that led when the last report arrived. This is the existing
  directory check, and covers a killed program without shell integration.

**Notices.** Raised when the summary becomes blocked (`warning`), done
(`info`), or error (`error`) and the tab is not shown. Repeating a state raises
nothing. The title is the tab's label, the message the program's, or "Finished",
"Needs your input", or "Failed". Every one times out, since the tab keeps the
mark, and offers Show Terminal.

A command terminal ending while not shown raises `info` for exit code 0, else
`error` with the exit code or signal. It is skipped when the program already
reported that same result. A run killed to be replaced raises nothing.

OSC 9;4 never raises a notice: it describes a progress bar, not a result.

## Exclusions

- Commands typed in a shell raise no notice when they end: Knot cannot see
  that without shell integration (D039).
- System notifications, and notices for a shown tab while Knot is not the
  active app: D307.
- An extension API for the status, a list of all agents, and a setting to turn
  these notices off.
- A progress ring. D200 reuses the spinner and percentage.
- Merging a program's own OSC 9 or 777 notification with its status notice.

## Checkpoints

### 1. Engine reports and the status model 🚧

- `TerminalEvent` gains program status, progress, and prompt start.
- A gpui-free `ProgramStatus` in `knot-model`: records, clearing, limit,
  progress, stale clearing, and the summary with and without seen results.

**Implementation context:** register the callbacks in
`crates/knot-terminal/src/events.rs`, mirroring `desktop_notification`; the
bindings are in `ffi.rs` (`GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS`,
`_PROGRESS_REPORT`, `_SEMANTIC_PROMPT`). `session.rs` ignores the new events
for now. The model goes in a new `crates/knot-model/src/program_status.rs`,
with plain types that the application converts to: `knot-model` does not
depend on `knot-terminal`.

**Tests:** `crates/knot-terminal/tests/queries.rs` for both reports, the prompt,
a full reset, and the support query's answer; unit tests for the model.

**Review gate:** `just check`; review the model's API.

**Model:** Sonnet

### 2. Status on the tab

- The session keeps a `ProgramStatus`, updates it from events, and clears stale
  states.
- The tab's icon slot, percentage, and tooltip. Done and error stay until the
  next report for now.

**Implementation context:** `apply_events`, `start`, `finish_exit`, and
`schedule_directory_check` in `src/app/terminal/session.rs`; the process group
is `Pty::foreground_pid`. Clearing must run even when the directory is
unchanged. Replace `terminal_run_icon` in `src/app/product.rs` and its use in
`src/app/product/render.rs`; `Spinner` is in `src/app/icons.rs`. Add missing
glyphs to `assets/icons` and `src/app/assets.rs`.

**Tests:** `session_tests.rs` for restart, exit, prompt, and a killed program in
a shell; `product/tests/terminal.rs` for the slot, next to
`a_command_terminal_tab_icon_follows_the_run`.

**Review gate:** run Claude Code in a terminal: working, a permission prompt,
then `kill -9` it. Run `printf '\e]9;4;1;42\a'; sleep 5` for the percentage.

**Model:** Opus: stale clearing depends on process and event ordering.

### 3. Unseen results and stripe dots

- Done and error disappear once the tab is shown.
- Dots on hidden tool windows, with the new warning badge.

**Implementation context:** mirror `bell_marks`, `mark_bell`, and
`prune_bell_marks` in `crates/knot-model/src/workbench/terminals.rs`. Badge
precedence is in `src/app/product/stripes.rs`; `ToolBadge` is in
`workbench/tools.rs`, and its names in `src/app/extensions/host/handlers.rs`,
`crates/knot-host/src/js/knot.d.ts`, and `product/driver/window.rs`.

**Tests:** model tests beside the bell's; a UI test like
`a_bell_marks_background_tabs_and_hidden_tool_windows`; `setBadge("warning")`.

**Review gate:** let Claude Code finish in a background tab, then in a hidden
Terminal window, and show each.

**Model:** Sonnet

### 4. Notices

- Notices for status changes and for command terminals that end.
- Move the lasting behavior into `docs/architecture/terminal.md` and the
  Terminal decision, then remove this plan and the roadmap item.

**Implementation context:** decide which notice to raise in `program_status.rs`
from the summaries before and after. Emit a `TerminalSessionEvent` from
`apply_events`, and handle it where `create_terminal_running`'s subscription calls
`raise_terminal_notice` in `src/app/product.rs`; that helper gains a severity
and `auto_dismiss`. "Not shown" is `terminal_shown` in
`workbench/terminals.rs`.

**Tests:** model tests for transitions and duplicate results; UI tests beside
`a_terminal_notification_becomes_a_notice_that_shows_the_terminal`, for a
background and a shown tab, a failing command, and a keyed rerun.

**Review gate:** start a task, switch tabs, and wait for it to end; do the same
with a Claude Code turn.

**Model:** Sonnet
