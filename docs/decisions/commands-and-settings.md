# Commands and settings decisions

The command namespace, key routing, keymaps, and the settings store. The
[decisions index](../decisions.md) lists every topic, and the
[documentation guide](../README.md#decisions) sets the entry rules.

## Commands and keymaps

One semantic namespace and dispatcher serves keys, menus, palette, and scripts.
Captured presentation authority preserves intent across focus changes and awaits
without granting ambient access to whichever window is active later. Bounded
awaited composition supports reuse without a general task graph; ordinary
functions remain preferable when a caller needs a semantic return value.

Knot resolves keymap precedence itself because gpui's context depth cannot
express defaults beneath a last-write-wins stack. It matches keys itself too:
gpui matches the contexts of the last rendered frame, so bindings had been
registered by key and view kind alone, and a sequence bound in one package's
context then held its first key in every editor and resolved to nothing where
the context was off; an installed package's `z b` swallowed Vim's `zb`. Matching
outside gpui also keeps key handling free of windows, so windows without one and
package cases need none.

Writers are not ranked by owner. Configuration is code that runs in order, as in
Emacs and Neovim, so the latest write wins and personal overrides belong in
`post-init`. VS Code and Zed rank the user's keymap above extensions only
because it is a declarative file with no place in a load order. View-specific
bindings still beat global ones, as Emacs mode maps beat the global map. The
accepted cost is that a package restarted or binding late beats earlier personal
writes until Knot restarts; this is rare, and settings behave the same way.

Default bindings are a preset beneath every write, like Zed's base keymap, so
switching presets never overrides extension or personal bindings. Presets follow
the theme rule: the Knot preset is native data, because typing and saving must
work before packages start and when they fail, and other presets are
registrations. The selection resolves at startup completion
and on change rather than on registration, which keeps package load order out of
the first keystroke. On Windows and Linux terminals
follow VS Code and Zed in leaving plain ctrl chords to the shell; on macOS editors
take the Cocoa Emacs keys every native text field accepts.

A preset file may patch the Knot preset with `"base": "knot"`, because another
editor's preset is mostly Knot's with some keys changed, and a full copy would
miss every later binding. Knot is the only base: chains between registered
presets would make the result depend on package load order. A file cannot branch
on the platform, so it carries per-platform lists; registrations from code
branch themselves.

Modal editing keeps its grammar in JavaScript over three generic primitives: key
contexts, context-scoped bindings, and text bindings. Counts, operators, and
pending state cannot be native sequences, because a pending sequence times out
and counts cannot be enumerated as bindings. A context is one more scope fact,
so context bindings follow the settings rule rather than gpui's context depth.
Text bindings follow VS Code's `type` override scoped to a context, as an Evil
state map has its own default binding, and receive text after keyboard layout
and IME, so symbols are right on any layout.

Keys after a key-invoked extension command wait for it and replay in order,
for every command without opt-in, rather than adding a synchronous host API:
native painting and raw input never call JavaScript, and a busy isolate would
block the foreground. On Apple M1 Pro/macOS release builds under the gpui test
dispatcher, a key bound to a command awaiting `setSelection` reached the
committed caret at p50 169–176 µs, p99 245–277 µs, and a no-op command at p50
21 µs, so most of the path is the foreground request and the turn's resumption;
a real window adds its wakeup latency within the frame margin. Text typed right
after the key landed before the commit in 199–200 of 200 trials without ordering
and in none with it. Releasing the hold on focus loss and after one second keeps
a command awaiting a picker from swallowing its typing and a stuck extension
from keeping the keyboard.
Accepting an extension's picker or input holds the same way until the command
tree that owns it settles, rather than the picker buffering keys while its rows
are pending: keys typed after Enter then follow focus to whatever the command
opens instead of landing in the view focus returned to.

Overlapping bindings are not conflicts, because the latest write winning is the
rule rather than an error; Show Keybindings lists every slot instead. The
palette lists commands by title because names are an addressing scheme. Low-level
commands opt out of it with one flag, and a command that does not apply to its
target declares a conjunction of key-context and view-kind terms, without
VS Code's expression language, so the palette can leave it out. Recently used commands rank first, as in VS Code, and
persist because rebuilding the list each run would lose the ranking that
makes the palette fast.

Reference: [commands](../architecture/commands.md).

## Application settings

Settings work like Emacs variables: one in-memory store that all code writes,
where a later write replaces an earlier one whoever made it; ranking writers by
owner was rejected for the same reason as for keymaps. Nothing is persisted
natively, because config and packages rebuild the store on every launch; a
settings UI is an extension that keeps its choice in its own storage and sets it
again at start.

A scope is a set of facts, and the match with the most facts wins, with ties to
the latest write, so a scoped value beats an unscoped one however late that is
written, as an Emacs buffer-local value beats `setq-default`. Ranking by fact
count keeps one rule that new facts, such as the path that project settings
use, extend without new precedence.

Values scoped to a document end with it, because they are state of a document
that exists only while it does, and keeping them would leak one entry per file
ever opened. The buffer carries its document's identity as a stamp rather than
views looking it up, because tab size is read for every painted line.

Definitions follow `defcustom`. Values may precede their definition because
`pre-init` runs before packages start, and undefined keys stay inert, as in
Emacs. Teardown keeps values, which belong to nobody, so Restart Extension needs
no rewrite. A setting that names a contribution, such as a theme, holds only the
name and falls back when it is unregistered, so values never depend on package
load order.

Detection overrides are lifecycle-owned claims (`languages.associate`), not a
setting. A map-valued `files.associations` was built and reverted: a map is one
value, so one writer's `set` replaced every other writer's patterns, teardown
could not remove a package's entries, and a merging write would still leave
entries without owners.

References: [extension host](../architecture/extension-host.md#settings),
[editor views](../architecture/editor-and-languages.md#editor-views), and
[languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages).

## Project settings

Project settings live in a `.knot/settings.json` file attached to a folder,
not to a project, because a folder can belong to several projects. Keeping
values in the `@knot/projects` record was rejected because the values would
not travel with the repository. The file is declarative JSON. A JavaScript file
was deferred to workspace trust (D124), because running code from a cloned
repository needs consent first. Discovery follows EditorConfig, walking from the
document's folder up to the root, rather than reading only workspace roots: a
file opened alone still gets its settings, and `.editorconfig` reuses the same
walk.

`path` is an ordinary fact rather than a separate layer with its own
precedence, so the fact-count rule still covers everything. The files are
ordered by writing them root-down, which is EditorConfig's nearest-file rule.
As a result, a path value and a document value tie and the later write wins,
which was accepted: editing the file is a deliberate choice that should take
effect. The reader is a bundled package on the public API instead of native
code, so EditorConfig needed no native change. It maps sections to `path`
globs and writes before `.knot/settings.json`, so the folder's own file wins.
Ignoring `unset` and `root = true` keeps it to plain writes: honoring either
would need a way to reset values below a folder or to exclude farther files.
Keys read without context ignore path values, since following the project would
need a path at every read.

Reference: [project settings](../settings.md#project-settings),
[extension host](../architecture/extension-host.md#settings).

## Menu items

Menus are registrations (`menus.add(location, item)`), not hard-coded lists.
Bundled packages fill the tab and content menus through the API every extension
uses, so a package can add, reorder, or scope entries without native changes. A
separate call, rather than a field of `CommandOptions`, lets one command appear
in several locations with different arguments. Items scope by view kind and key
context with the keymap's rule, so one scope vocabulary covers keys and menus.
Order comes from group, order, and title, never activation order, so menus stay
stable across restarts. A menu item is only a command with arguments and
placement, so one title and icon serve the palette and every menu; a label
needed in a menu alone means a command of its own.

A menu acts on the clicked surface through a captured target and does not move
focus; the alternative, focusing first, changes what the user was working in
only to run a command on something else. A command whose condition is false
for the clicked surface shows disabled rather than hidden, so menus do not
reshuffle as state changes; an unavailable command does nothing.

The menu bar stays native: it must exist before extensions start and where none
run (macOS with no window, the configuration error window). Contributions join named
native groups, and the bar is set again when the registry or which commands
are unavailable changes. Contributed items use a window-only action so they are
disabled with no window.

Commands act on a captured resource (`context.resource`: the clicked tab or
row, else the selected row, else the focused editor's document), so a file
command serves every surface without knowing where it ran. Items for a file
or folder go once in the shared `resource` location, which every tab and tree
row with a resource appends, rather than per surface as in VS Code (one menu
per view) or JetBrains (one action group per tool window), where each package
repeats them. `resource:<kind>` conditions are evaluated natively, so no
JavaScript runs before a menu opens. A tree whose rows reference files rather
than stand for them opts out of the whole location and lists what it wants as
row actions, naming another package's command if need be; letting items
declare which trees they suit was rejected as a vocabulary built for one case.

Excluded for want of a consumer: contributions to another package's tree rows
(row actions belong to the owning provider), submenus and checkmarks.

References: [context menus](../architecture/commands.md#context-menus) and
[menus](../architecture/commands.md#menus).
