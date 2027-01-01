# Terminal sessions and views

Part of the [architecture](../architecture.md). [Decisions](../decisions.md)
records rationale; deferred work lives in the [roadmap](../roadmap.md).

A terminal tab lives in the center or in its [home
container](workbench-and-lifecycle.md#workbench-and-protected-closure). The Terminal container, New Terminal, New Terminal in Editor, New
Terminal Here (a folder's `uri`, offered by the Explorer's folder rows), and
`terminal.toggle` (ctrl-`) belong to the bundled `@knot/chrome` package;
the engine, restore, and sessions stay native. The Tasks container belongs to
[`@knot/tasks`](../extension-api/tasks.md). A terminal is labelled after its
shell with the lowest free ` (N)` suffix from 2 in its window, and reads the
same in the tool window and the center. While the program has set a non-empty
title (OSC 0 or 2) the tab shows it instead, without a suffix; Rename Session
sets a name that wins over any title, and layouts keep only such explicit
names, since a restored session starts a new shell. Terminal tab labels end
with an ellipsis at a maximum width, and the tooltip shows the full label. `terminals.open` takes the destination as `location`, `"editor"`
or a container's view ID. Window layouts restore a container's terminals in
it, and a layout naming a container that has not registered drops its tabs.

The application registry owns stable `TerminalSession`s. A session owns its PTY,
libghostty terminal, process status, authoritative size, session preferences, and
event delivery. The [knot-terminal](../../crates/knot-terminal/src/lib.rs) PTY
reads and writes on its own threads; the reader feeds output to the terminal
under a mutex, and the foreground holds that lock only to update the render
state it paints from. Repaint wakeups coalesce; protocol requests, replies, and child exit retain order
in a process-generation-scoped queue. Restart replaces the process and terminal and
rejects old events, carrying the prior grid's lines into the new session
above a `--- terminal restarted ---` divider with new output continuing
below. Shutdown and child reaping run off the foreground.

A session opened with `command` runs that program, found on the login-shell
`PATH`, instead of the login shell. Its tab is labelled by
the opener's `name`, else the program's file name, which a title overrides; its
icon is `play` while it runs and [reports nothing](#program-status), then `check` or `circle-x` in the `success` or
`error` color until the next run. Every session appends a bold status line to
its output when the program ends, and an ended terminal offers a chip in the
corner: Restart for a shell, Rerun for a command, which runs again with the
arguments, environment, and directory it was opened with. A command terminal with a `key` is reused by a later open with
that key in the same window: the running process is killed, the tab shown, and
the new run starts with cleared output, or with the old output above a divider
when `append` is set. Layouts drop command terminals. Splitting one in the
center opens a plain shell; in a tool window, Split is unavailable.

A new session's working directory is chosen when it is created, and Restart
starts a new shell in the session's current directory. The opener chooses it: `@knot/chrome`'s New Terminal passes the focused
terminal's directory, else the root containing the last focused document, else
the first root. Splitting a terminal pane uses the split terminal's current
directory, and a session opened without one starts in the first local root, else the home directory. A
terminal tab restored in place starts in its recorded directory, or the home
directory when that no longer exists; restoration installs a window's roots
before its layout.

A session reports its shell's current working directory: the last local
directory the shell reported through OSC 7, 9, or 1337 since it started
([`local_directory`](../../crates/knot-terminal/src/directory.rs)), otherwise
what querying the terminal's foreground process returns on macOS and Linux
([terminal/process.rs](../../src/app/terminal/process.rs)), otherwise the
last directory found, so an ended shell keeps it, otherwise the directory it
started in. A directory on another host counts as unreported. A
captured layout records it. Once output has been quiet for half a second the
session checks it again, since a shell redraws its prompt after each command,
and a change re-captures the layout of the window holding the terminal, so
even a crash restores the latest `cd`.

`TerminalView` owns focus, layout, scroll interaction, drawing, and input. An
attachment lease gives one view input/resize authority. Releasing it does not stop
the session; natural exit retains the final grid, and startup failure remains
visible and restartable. Protected closure removes affected registry entries and
stops their sessions after document decisions succeed.

Measured view geometry supplies drawing, baseline, cell hit testing, viewport
size, and PTY pixel dimensions at the destination window's scale. Cells are
measured for `font.size` and the `font.*` family settings resolved under
`{ view: "terminal" }`, with the size times the zoom factor; cell height
follows `font.lineHeight`, which defaults to 1.0 in terminals and 1.2
elsewhere, with the baseline centered in the
cell. A change resizes the PTY grid. Fallback glyphs
stay within emulator cell allocations. Each cell is shaped and clipped alone,
except that with `font.ligatures` on, consecutive single-width ASCII
punctuation cells on one line that draw identically are shaped as one run
clipped to their cells, so ligatures such as `->` form; letter ligatures do
not. Glyphs paint at physical-pixel-snapped cell origins with fixed cell
advances; the pieces of one run share the run's clip, so a ligature glyph's
ink can overflow into its cluster's blank cells. On macOS the
application turns off font smoothing at startup, so glyphs rasterize at
their natural stem weight rather than thickened by luminance. Selection is the terminal's
own, tracked
across scrolling; application mouse reports use viewport cells. Geometry is remeasured after resize
or attachment handoff. Typography and bootstrap metrics live in
[terminal layout](../../src/app/terminal/layout.rs) and
[session](../../src/app/terminal/session.rs).

Keyboard input follows command/keymap precedence. Keys the keymap leaves to
the terminal become key presses that libghostty encodes in the protocol the
program requested, legacy, the Kitty keyboard protocol, or modifyOtherKeys;
Option acts as Alt, Option-Left and Option-Right send the shell word
motions as in Ghostty, and Command and Super chords never reach the program
([keyboard input](../../src/app/terminal/input.rs),
[encoders](../../crates/knot-terminal/src/input.rs)).
Focus reports require both exact view focus and native window activation. Detach
reports focus loss before handoff; stopped or detached views cannot write input.
Keyboard/paste reveals the live grid, while focus reports and emulator replies
preserve scrollback. Paste uses the PTY channel, normalizing plain input and
sanitizing bracketed paste. Files dragged from another application onto a
running terminal paste their shell-quoted paths the same way. OSC 52 does not
access the clipboard; additional protocols remain deferred in the roadmap.

A bell rung while the terminal's tab is not shown, because another tab of its
pane is active or its tool window is hidden, marks the tab with a `bell-ring`
icon in the `notification.info` color and, unless a contributed badge is set,
the hidden tool window's stripe button with the info dot. The workbench model
keeps the marked tabs and clears a mark when its tab is shown. A bell in a
shown terminal does nothing. A desktop notification (OSC 9 or 777) raises an
`info` [notice](workbench-and-lifecycle.md#notifications) in the window holding the terminal, even while
it is focused: the title is the program's, or the tab label when it gives none,
and the message is the body. Its "Show Terminal" action runs `terminal.show`
with the session number, which reveals the tool window, shows the tab, and
focuses it. A session turns these engine events into gpui events, and the
application applies them in the window whose workbench holds the session.

## Program status

A program reports what it is doing with OSC 7501
([specification](https://www.superlogical.com/rex/docs/build/program-status))
or its progress with OSC 9;4. Handling OSC 7501 makes libghostty answer its
support query, which programs such as Claude Code wait for. The session's
[`ProgramStatus`](../../crates/knot-model/src/program_status.rs) keeps the
reported records and sums them up as the most urgent one: blocked, error,
working, then done. Progress counts only while there are no records other than
seen results.

The tab's icon shows the summary: a spinner while working, with the percentage
when known, `pause` for paused progress, `circle-alert` while blocked, `check`
when done, and `circle-x` for an error. The tooltip lists the records' texts. A
hidden tool window's stripe button shows the dot of its most urgent terminal:
error, warning for blocked, or info for done or a bell.

A done or error record counts until its tab is shown, by the rule bells follow.
The other states are dropped when a shell prompt starts (OSC 133), when the
process ends, or when output is quiet and the foreground process group is not
the one that led at the last report, which covers a killed program without
shell integration.

When the tab is not shown, or no Knot window is active, a notice is raised as
the summary of the records becomes blocked (`warning`), done (`info`), or error
(`error`), and when a command terminal's program ends, unless the program
reported that same result. A run killed to be replaced raises none, and neither
does progress. The notice carries the tab's label and the program's message, times out whatever
its severity, since the tab keeps the mark, and offers Show Terminal.

## Mouse and links

A mouse press chooses application reporting or local selection through release,
even if modifiers change. Shift forces local interaction. Local selection is
libghostty's selection gesture: a click selects cell by cell, a double click a
word, a triple click a line, and a drag extends by that unit, with a cell
joining a drag once the pointer passes its middle. The view passes the press
its platform click count and the emulator owns the rest. A right press that is not reported opens the
terminal's `content` menu. Wheels choose their
current route independently. The session-local reporting toggle survives restart
and handoff without changing application-requested modes. Disabling it balances
active reports before local selection takes over. Focus, geometry, detach, restart,
and mode changes invalidate gestures without sending old-process releases to a
replacement. Gesture ownership lives in
[terminal/mouse.rs](../../src/app/terminal/mouse.rs); libghostty's mouse
encoder chooses the reported events, wire format, and coordinate limits from
the terminal's modes. A release past a format's limit is reported at the last
reported position. The [mouse fixture](../../scripts/terminal-mouse-fixture.py)
supports native acceptance.

Link lookup uses the painted frame's cells, soft wraps, and OSC 8 destinations;
cells with the same OSC 8 URI form one link. Explicit destinations take precedence; unsupported explicit schemes suppress text
detection. Only complete HTTP(S) destinations are actionable. Modifier-click owns
the gesture ahead of mouse reporting; release revalidates the displayed
cells, process, destination, and geometry. Output or lifecycle changes invalidate armed
links. Link recognition lives in [terminal/links.rs](../../src/app/terminal/links.rs).

File locations (`path:line:col`, Python and Java frames, `file:` URIs, and OSC 8
`file://` links with a local host) are detected natively by
[file_links.rs](../../crates/knot-model/src/file_links.rs) on every paint, but
only become links while the link modifier is held: a background job resolves
the viewport's candidates, against the terminal's current directory, then the
window's workspace folders, then the file index for Java class suffixes, and
the displayed frame's generation drops stale results. A location naming one
file opens it at its line and column in the window's center
(`open_document_at`); one naming several lists them in an anchored popup list
under the clicked cell. The window side lives in
[terminal_files.rs](../../src/app/product/terminal_files.rs).
