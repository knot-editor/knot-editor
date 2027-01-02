# Commands and keymaps

Part of the [architecture](../architecture.md). [Decisions](../decisions.md)
records rationale. Public API contracts live in [knot/commands.d.ts](../../crates/knot-host/src/js/knot/commands.d.ts).

## Dispatch

The application owns one foreground catalog for definitions, name ownership,
and admission. Keys, palette, menus, and scripts invoke the same semantic commands
and structured outcomes. The palette captures its origin before taking focus.

Each definition carries a title, an optional description, search keywords
(hints that are never shown), and whether the palette lists it; native input commands such as cursor movement opt out, and
extensions pass the same metadata to `commands.register`. The palette is Search
Everywhere's Actions tab (a bundled extension): `workbench.show-command-palette`
runs `workspace.search-everywhere` with `{ tab: "actions" }` when it is
registered. The tab shows each command's title, description, and the binding
shown for the origin's view kind (`commands.list` reports it: the argument-less
binding with the fewest keystrokes, then the shortest text, then the latest
write), matches titles, names, and keywords (a keyword hit ranks below
title and name hits and highlights nothing), and orders commands chosen there first through
`history`. When the command is not registered, because extensions failed to
load or the package is disabled, a minimal native palette lists the commands by
title only, matched natively, so a failure remains diagnosable.

A definition may carry a condition, `when`, a list of terms that must all
hold: a key context name, `!name`, `view:<kind>`, `!view:<kind>`,
`language:<id>`, `!language:<id>`, `resource:<kind>`, or `!resource:<kind>`. Admission
checks it on every path (keys, palette, menus, scripted and nested invocations)
before routing, and a false condition is the unavailable outcome; the palette
and `commands.list` leave such commands out. Handlers still report
`commands.unavailable()` for state that changes quickly, such as the caret. A
term looks its name up in the application's key contexts, the target's window,
and the target's focused view; `view:<kind>` holds for the focused view's kind,
and `language:<id>` for the language of the editor the command targets, else,
while focus is on no editor (as in the file tree), of the center's active
editor; `resource:<kind>` holds when every resource of the command is a `file`,
`folder`, or `root`.
Window and application contexts, like the view's, belong to the lifecycle that
set them, and Knot sets its own, such as `workspace.multiRoot` while a window
has several roots. Native `#[command]` declarations take `when = ["…"]`;
extensions pass `when` in the registration options, which refuses a malformed
term, and set window and application contexts with `workbench.setKeyContext`,
which teardown clears. The model owns the condition and its scope in
[commands/condition.rs](../../crates/knot-model/src/commands/condition.rs).

Annotated native handlers declare metadata and typed async signatures; linked
adapters assemble catalog entries and generated name constants. Distinct routing
participants may share a name and metadata. Assembly rejects duplicate
participant entries or conflicting metadata. Dynamic extension ownership remains in the
application catalog. Declaration contracts live in
[commands/declarations.rs](../../src/app/commands/declarations.rs).

An invocation captures the
[window](workbench-and-lifecycle.md#windows), its focus by identity (layer,
pane, and tab), workbench, tab, surface, and exact presentation, with no native
window or focus handle. A window with no focused pane, such as one with an
empty center, captures no tab: commands that need one report unavailable, and
New, Open, and terminal commands open in the center. When the empty center
shows a package's layout view, it captures that layout and its focused view in
place of a tab, valid while the center stays empty. Routing offers it to the
captured focused view, then workbench, then application. Commands, native editing and movement
included, run against a window without a native window.
Participants synchronously claim/decline before starting typed async work; all
declining produces unavailable. Raw text, IME, pointer, scroll, and terminal bytes
remain view input protocols.

Focus changes cannot redirect an admitted command. Pending work revalidates the
captured window and presentation before foreground access: the window must be
open and still show the captured workbench. Same-pane reorder
preserves authority; replacement or transfer invalidates it even under unchanged
document identity. No foreground borrow crosses an await.

Owned command contexts run short foreground closures in the current dispatch
turn, after the active window update releases its borrow, preserving order with
subsequent key events and raw text input. Only suspended futures move to gpui's
executor. This also keeps extension participant selection synchronous, including
inline children. Dialog and protected-close handlers await semantic completion.

## Keymaps

One application-owned registry retains a preset slot and lifecycle-owned slots,
then derives a merged effective map. The selected preset's bindings are defaults
beneath every extension and personal-config binding. Among those, the binding
whose scope requires the most facts of the focused view wins (a view kind and
one of its key contexts, then a view kind, then global), and the latest write
breaks remaining ties.
Removing a lifecycle's ownership reveals earlier writes. A binding whose
command's condition is false does not match, so the next-ranked binding for the
key, or native input, gets it, in pending sequences and text bindings too; a
command that reports `commands.unavailable()` still swallows its key. Null
unbinds leave raw input available.

The Knot preset is native data for each platform: `secondary-` entries become
cmd on macOS and ctrl on Windows and Linux, and per-platform tables add
movement keys and, on macOS, the Cocoa Emacs editing keys in editors.
Selecting any preset, Knot's or a registered one, adds this on Windows and
Linux: every global binding whose first keystroke is ctrl with a
printable character other than backtick is unbound in terminals, so the shell
receives readline and job-control keys, and terminals copy and paste with
ctrl-shift-c and ctrl-shift-v. Named keys such as tab and pageup, and ctrl-`,
stay global because shells do not read them, so tab navigation and Toggle
Terminal work from a terminal. Go to File keeps ctrl-p in terminals, as in
VS Code, so the file finder opens from every surface. On every platform Shift+F10, which opens the
focused tree row's or editor's context menu, is unbound in terminals, whose
programs read function keys.
Extensions register further presets by name, lifecycle-owned like themes, from
code or as [manifest](extension-host.md#declarative-contributions) files, which
`KeymapPresetSpec` resolves for the platform, over the Knot preset when they
name it as `base`. The `keymap.preset` setting selects one when startup
completes, whenever the setting changes, and when a package restarts; an unregistered name selects Knot, and installing a preset
replaces the whole slot. A preset binding for an undeclared view kind is
skipped.

Knot matches keys itself. Every key-down in a window passes one interceptor,
ahead of gpui's key handling and text input, which hands it to the window; a
window without a native window takes keys directly. While the workbench has
focus, the window's key router
(`crates/knot-model/src/commands/key_router.rs`) matches the key with the focused view's
kind and live key contexts. A key that begins a binding resolving to a command
there waits for the rest of its sequence; a completed binding enters command
dispatch. Any other key goes to the surface with Knot-side focus, whose state
handles its own keys, such as a tree's arrows, the palette's Enter, or a
terminal's bytes, and a key that surface ignores becomes typed text, as if
unbound. While a context menu is open the window's focus layer is `Popup`:
the router still matches first, so global and extension bindings win, and a
key it leaves goes to the menu. Every menu is Knot's own
`src/app/popup_menu.rs`, to which the window hands the key: Up and Down move
over the enabled rows, Enter runs one, and Escape closes it. A menu takes
focus and reports dismissal, a click outside, or blur; the window ends the
layer then and refocuses the active surface. A sequence that stops matching runs its longest bound prefix, or
delivers its first key natively, and routes the rest again, and a pending
sequence flushes the same way after one second or ends when focus moves.
A keystroke may be a modifier tap (`shift`, `ctrl`, `alt`, `cmd`): gpui
reports a modifier released with no key pressed since it went down as one,
and the window cancels it when a mouse button went down meanwhile, so
`shift shift` is a two-tap sequence. A sequence waits only 400 ms after a
tap; a tap that continues no binding is ignored, and no surface receives one.
Display shows taps as `⇧⇧` on macOS and `Shift Shift` elsewhere. Keys
typed in the palette or a transient interaction skip the router and go to
them, except in a [picker](#picker-keys). Menus and palette commands bypass keymaps. gpui holds bindings only for
menu key equivalents and the entitlement-consent window's Quit.

A web page holding the keyboard sees keys before the window
(`crates/knot-webview`, macOS only; pages on Windows and X11 get every key).
Its key monitor hands each key-down to the window's routing first: a key it
claims never reaches the page, and any other key goes straight to the page,
except a `⌘` key, which passes through the window so the menu can take it.
A key the page sends back unused is dropped, and the keys of a sequence that
stops matching replay into the page from their native events. A key that
arrives while the application is in use goes to the page. With a web leaf
focused, the clipboard, select-all, undo, and redo commands act on the page.

Synchronous JavaScript keybinding calls form an ordered atomic batch per V8 turn.
Changed effective maps rebuild bindings across windows; host-response ordering is
specified in [transport](extension-host.md#handler-declarations-and-transport).

### Editor bars

While a field of an editor bar has Knot-side focus, the router resolves keys
against the native view kind `bar` and the focused bar's ID as its only key
context, instead of `editor` and the editor's own contexts. Editor-kind
bindings, such as movement and editing keys, therefore never reach the field;
global bindings still apply. Commands a bar key runs capture the bar's editor
tab, so `editor` and `buffer` are the bar's. Keys the keymap leaves go to the
field's text input. Tab and Shift+Tab are native form keys with no command or
binding: they move focus to the next or previous field across the editor's
bars, top to bottom, wrapping, and never insert text. Up and Down in a field
that has history recall its entries natively, before the text input sees them.

### Layout fields and controls

A layout's focus stops are its checkboxes, dropdowns, and enabled buttons,
its trees, and its framed editors, in layout order
(`crates/knot-model/src/focus_stops.rs`). A row of controls is a member of
the view tree whose focused item draws a focus ring. While it has Knot-side
focus, the router resolves keys against the view kind `controls` with no
contexts, and keys the keymap leaves are native: Tab and Shift+Tab move to
the next or previous stop, wrapping, Space toggles a checkbox or presses a
button, Enter presses a button, and Space, Enter, or Down opens a dropdown. A
tree takes Tab the same way. A framed editor holds the native `field` key
context, which ranks below `completion` and `lineAction`, and the Knot preset
binds Tab and Shift+Tab there to `layout.focus-next` and
`layout.focus-previous`; an unframed editor keeps Tab for editing.

### Modals

A window shows at most one modal (`src/app/product/modal.rs`): a layout in a
gpui `WindowKind::Dialog` window, a sheet on macOS, which the OS ties to the
window and which blocks it. gpui attaches a dialog to the main window, so
only the main window opens a modal. The dialog belongs to the window as its
native window does: it hands the window its keys, text, menu commands, and
clicks, and closes with the window or through its close button. While it is
open the window's focus layer is `Modal`, focus meant for the workbench
lands on it, and a controls dropdown opens in the dialog. No picker, input,
or palette opens over it. The router resolves keys against the focused member's view kind and
contexts, plus `modal:<id>`, and a global binding applies only to an
`Application` command such as Quit or to an editing command (Undo, Redo,
Cut, Copy, Paste, Select All), which the focused member takes; the menu bar
disables every other command. Keys the keymap leaves reach the member as in any layout, and an
Escape left unclaimed closes a dismissable modal. Commands run in the modal
target its focused member, and `modal.close` closes the modal of its target.
A package opens one with `workbench.openModal`
([UI API](../extension-api/ui.md#show-a-modal)); the host owns it per
lifecycle, tells its owner why Knot closed it, and closes it on unload.

### Floating windows

A [floating window](workbench-and-lifecycle.md#windows) matches a key against
global bindings alone, for an `Application` command, an editing command, or
Close Tab; any other key goes to its focused view, and its menu bar disables
every other command. Close Tab, Close Window, Minimize, and Zoom act on the
floating window, an editing command on its focused row of controls (Copy
copies a selectable label's selection) or editor, and any other `Application` command
on the workbench window activated last, or with none on the application.

### Editor popovers

An editor with open popovers holds the key context `popover:<id>` for each, so
bindings under it apply while the editor has focus. With focus inside a popover
view, the keymap resolves against that view's own contexts. Escape closes a
popover before the keymap sees it, so a modal package's Escape binding cannot
shadow it: the popover with focus, else the newest, of the command's editor or
of the editor a focused popover view floats over. It does nothing while a bar
field has the keys or a key sequence is pending, and reaches the keymap when no
popover is open.

### Completion keys

While an editor's completion list shows, the editor holds the native key
context `completion`, and the Knot preset binds there:

- Down and Ctrl+N to `editor.completion-next`, Up and Ctrl+P to
  `editor.completion-previous`
- Enter to `editor.completion-accept`, which replaces the typed prefix
- Tab to `editor.completion-accept-replace`, which also replaces the rest of
  the word after the caret
- Escape to `editor.completion-dismiss`

The `completion` context outranks every other context the editor holds, extension
contexts such as a modal package's included, so the list's keys win while it shows.
The native `lineAction` context of a
[generated view](semantic-ui.md#generated-text) ranks next, so Enter runs the
caret line's command in Vim's normal mode too.

Ctrl+Space and Alt+Escape run `editor.show-completions` in any editor
(macOS can reserve Ctrl+Space for input-source switching). The list commands are
hidden from the palette and are not recorded; an accepted item records the
text it typed instead (see [Recording](#recording)).

### Picker keys

While a transient picker has Knot-side focus, the router resolves keys
against the native view kind `picker` with no contexts, and only bindings
scoped to that view apply: global and editor bindings stay blocked, as they are
for every transient surface. A key no such binding claims, such as typing,
Enter, and the arrows, goes to the picker itself. The Knot preset binds there:

- Tab and Shift+Tab to `picker.next-tab` and `picker.previous-tab`
- Cmd+Enter to `picker.accept-alternate`
- Cmd+K to `picker.show-actions`
- → to `picker.show-actions-at-end`, which the router only applies while the
  caret is at the end of the query and the highlighted row offers actions, so
  the field moves the caret otherwise

`picker.run-action { action }` has no binding; a package or a user binds a key
to it. These commands are hidden from the palette and run without a captured
tab, because they act on the window's picker. A picker without tabs or
actions ignores the commands that need them. The palette and inputs skip the
router.

### Key contexts

Extensions set named key contexts on editor views through the editor handle,
which keymap bindings can scope to.
The view keeps each context with the lifecycle that set it, so two packages'
contexts of one name are independent and teardown clears its own; contexts are
presentation state, never recorded in layouts. The router resolves
keys against the view's live contexts rather than a rendered frame's, which a
context set by the previous key may not have reached, and a sequence bound in
a context holds no key where that context is off. Menus and the palette ignore contexts, and a key that some
context unbinds shows no menu key.

### Text bindings

A text binding routes committed text that an editor would insert to a command
with `{ text }` as its arguments, scoped and resolved like key bindings but in
its own slots. Committed text, after keyboard layout and IME, reaches the
window before the editor inserts it: an editor offers it from its text input
handler through a router the window installs, and a window without a native
window types into the editor itself. Where the editor's text binding applies,
the window starts the key hold at once and dispatches
the command once the caller is done with the editor, since capturing a
command target reads it. Where a text binding applies, composition never
touches the buffer and the IME's commit routes as text.

### Ordered delivery

A key or fallback palette entry that dispatches an extension command holds its
window's later input until that command finishes, with or without a native window: the window queues
later key-downs before matching them, and committed text for the held editor,
in one queue. Release replays the queue in order, a key through the native
window's keystroke dispatch when the window has one and otherwise through the
window's own key path, so each key sees the state its predecessor
committed, as native commands already do by finishing in the dispatch turn.
Release replays one input per deferred step, letting a replayed Enter or
Backspace commit before the text typed after it. A replayed key or text that
starts another extension command holds the rest of the queue. The hold also
releases once a picker, input, or the palette takes focus, so keys typed ahead
of a command's input reach it, on the first key after focus leaves the held
view otherwise, and after one second, so a stuck extension never keeps the
keyboard. Composition preedit is not queued, since the IME already shows it.

Accepting a picker or input that an extension command shows holds the same
way, until the command and the children it invoked settle, so keys typed after
Enter reach whatever the command opens instead of the view focus returns to.
The held view is the one focus returns to; a command that opens a tab moves
focus, and the next key releases there. Enter on supplied rows that do not
answer the field yet holds from that Enter, with the waiting picker as the held
view; Escape then dismisses the picker and drops the held keys. The one-second
release starts once the picker confirms: the frozen picker takes no keys, and
Escape leaves it.

### Recording

An editor keeps the input recordings in progress as plain data, one list of
`{ command, arguments }` entries per recording, and appends to every one as
input arrives. The window appends a completed key binding's command when it
runs, unless it is a native command that does not act on the editor, such as
opening the palette or switching tabs, and a text binding's command with its `{ text }`. The view appends
other committed text, an input method's commit included, as `editor.type
{ text }`, and the editor appends an accepted completion as `editor.type
{ text, replace }`, whose `replace` counts the characters before the caret the
completion replaced, after one `editor.delete-forward` per character of the
word after the caret that Tab's acceptance replaced. Held input is recorded once, when the hold releases it.
Only these keyboard paths record: palette, menu, scripted, and nested
invocations, mouse input, composition preedit, and keys in a bar field do not,
so replaying a recording through `commands.invoke` never records itself.
`editor.type` is a native editor command, hidden from the palette, that types
as the keyboard does.

The host assigns recording IDs and records each one's owner, editor, and
handle, as it does for undo groups. Disposal, lifecycle teardown, and the
handle's release or stale tab end a recording; stopping returns its entries.

### Menus

Menus show each command's shown global single-keystroke binding through a
binding to the menu action in a context no element declares, so it labels the
menu without dispatching. The menus are set again whenever the keymap or the
menu registry changes. The menu bar stays native, so it exists before
extensions start; its items sit in named groups (`1_new`, `3_save`, ...), and
`menubar.file`, `menubar.edit`, `menubar.view`, and `menubar.go` items join the
native group of the same name or form groups of their own, ordered like context
menus. Go has no native items and shows once a package fills it. A contributed
item runs through `ContributedMenuCommand`, which carries its arguments and is
handled only by a window, so it is disabled with no window open. An item whose
command's condition is false for the active window's focused view is also
disabled: gpui validates actions by type, so such an item carries
`UnavailableMenuCommand`, which nothing handles, and the bar sets the menus again whenever that set of commands changes
(checked when the active window renders or is activated).
On macOS the application outlives its last window, so Quit, New, New Blank
Window, and Open… use a separate menu action that an application-level handler
also takes: with no window open, Quit quits and the others open a window and
run in it, while every other menu item is disabled because no handler takes
its action. Other platforms quit when the last window closes (see [native
window hot exit](workbench-and-lifecycle.md#native-window-hot-exit)).
macOS performs a menu's key equivalent only when the window leaves the key
unhandled, so a key that some view unbinds shows no menu key. Show Keybindings
lists every slot with its owner and the owner that overrides it, using the same
winner rule as resolution.

### Context menus

Packages fill context menus through `menus.add`; the registry in
`knot_model::menus` and the application global in `src/app/menus.rs` hold
items per lifecycle, and teardown removes them. Items sort by group, order,
then title, and an item scoped to a view kind or key context shows only where
the surface has it, by the keymap's scope rule; an item's `when` shows it only
where its condition holds. A menu opens through the shared
`src/app/popup_menu.rs`, and the window paints an item disabled when its
command's condition is false in the clicked surface's scope, and runs its
commands against a target captured for the clicked tab (`capture_tab_target`), not the focused one, so
focus and the active tab stay. The `tab` location opens on a tab header and
`content` inside an editor or terminal, from the pane's content area; the
`resource` items follow a tab's or a tree row's own items when it has a
resource, and run with that resource;
`workbench.show-context-menu` (Shift+F10) opens the focused tree row's menu or
the editor's `content` menu below the caret, and `workbench.show-tool-options`
(Alt+Shift+F10) opens the focused tool window's options menu (⋮) below its
button. Every item shows its command's key
binding as key caps, from the keymap's shown bindings for the clicked surface.
Menus paint no icons, like other editors' text menus; a menu may opt into an
icon gutter (`MenuRow.icons`), a native per-menu choice and not a `menus.add`
option, so a package cannot mix styles. Tree row menus group their actions by
`group` and `order` like `menus.add` items, with separators between groups. A terminal opens its `content`
menu on a right-click its program does not take, so mouse reporting, short of
Shift, keeps it from opening. While a menu is open the window's focus is
`Focus::Popup`: only global bindings match, and other keys reach the menu.

The breadcrumb dropdown ([breadcrumbs](editor-and-languages.md#breadcrumbs))
takes the same `Focus::Popup` layer but is native: it handles its own key
downs for typing and selection, because it filters and loads rows
asynchronously, which the popup menu does not.

### File commands

A captured target carries the resources the command acts on, resolved when it
is captured (`KnotWindow::target_resources`): those of the tree rows the
command was invoked on, else the clicked tab's document, else the selected rows
of the focused tree, else the focused editor's document. A row declares its
resource and whether it is a file or a folder; a folder that is a root of the
window's workspace is a root. JavaScript handlers read them as
`context.resources`, and `resource:` conditions test their kind, so neither a
native nor a JavaScript command needs to know where it was invoked.
`context.resource` is the lone one, null for several rows, so a command that
knows one file is unavailable rather than acting on part of a selection.

`file.copy-path`, `file.copy-relative-path`, `file.copy-name`, and `file.reveal`
are native commands in `src/app/product/commands.rs`. Each takes an optional
`{ uri }` argument; without one it acts on the target's resources, and is
unavailable when there are none. The copy commands write one line per resource;
Reveal needs a lone one. The relative path is below
the window root that contains the file, falling back to the full path, and Reveal
has the platform's label (Reveal in Finder on macOS). `@knot/chrome` lists them,
with Open in Terminal for folders, in the `resource` menu, so every tab and
tree offers them without depending on another package.

## Extension execution

The foreground bridge owns admitted invocation trees, presentation authority,
buffer capture, cancellation, and completion channels. The pooled runtime
schedules JavaScript. Nested invocation first selects a participant in the
parent's captured window; window-handled outcomes return to the bridge without
dispatching twice. A command starts when it is enqueued, so commands of any
packages, including two of one package, overlap; typing order stays with the
foreground [key hold](#ordered-delivery), which waits for a command's
completion. Same-lifecycle children run inline in the parent's microtask
drain; cross-lifecycle children await foreground completion. A parent may run
several children at once, each with its own frame, and cancellation and
settlement walk all of them. An ancestry cycle through the same registration
is unavailable; a chain through different registrations of one package is not.
A package whose commands must not overlap, such as Vim's key handling, takes
turns itself.

View-scoped extension handlers bind to live instances of a contributed view
registration. The focused instance claims before global extension handlers reach
the application participant. Disposal, lifecycle teardown, and window end
remove bindings; late results validate instance and lifecycle.

Contextual buffer/selection access validates the live invocation, caller lifecycle,
target authority, and exact presentation. Roots and children inherit the same
capture. The context carries the captured tab as `target.viewTarget`, so a
command needs no `windows.get` to learn which tab it runs in. Activation and
unrelated callbacks cannot borrow command focus. A valid
nontext target has a null buffer; contributed-view selection support is
limited to admitted contributed-view handlers. The capture also holds the
[view](workbench-and-lifecycle.md#view-tree) focused in the tab at admission, as
`target.focusedView`, the views above it as `target.viewChain`, and the center's
active editor as `target.activeEditor`. An editor
target receives an editor handle on that exact editor, whose selection and
view-state operations resolve the captured view on every call, so they reject
once the view leaves its tab, the tab closes, or the invocation tree ends. A
target captured without a focused view, such as a tab close, resolves the tab's
live focused editor. `workbench.editor(target)` instead binds a long-lived
handle to the exact editor view a `ViewNodeTarget` names, at any depth: the host
keeps the view's identity per lifecycle, and each call resolves it, rejecting
`InvalidTarget` once the view leaves its tab's tree or the tab closes, and never
following focus or a replacement. A tab moving to another pane or window keeps
its views, so the handle survives. A handle is the same editor interface under another authority,
carried to the native operations as one integer that cannot collide with
invocation IDs. After each committed application change the host drops the
handles whose tab is gone and queues one `onDidClose` notification, as a
payload-free root like setting changes; disposal and lifecycle teardown drop
handles without notifying. Explicit buffer access remains independent
of presentation lifetime; clipboard access is application-scoped.

An editor can open an undo group on its buffer, owned by the calling lifecycle.
The host records each open group with its owner, the opening editor, whose
selection at the group's end it hands to the history, and, when opened through
a handle, that handle. Disposal, lifecycle teardown, and the handle's release or
stale tab end it; a group opened through a command's editor is bounded by
disposal, teardown, or buffer closure, since the command's end must not close
a mode the next command finishes.

Outcomes report execution status rather than semantic values. Resource APIs return
committed data directly; ordinary functions suit composition that needs return
values without command routing. Cancellation and exactly-once response settlement
belong to [host lifecycle](extension-host.md#disposal-cancellation-and-teardown).
