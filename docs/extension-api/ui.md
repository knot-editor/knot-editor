# Tool windows, prompts, and status

Part of the [extension guide](README.md).

## Contribute a tool window

Register one lifecycle-owned view definition before or after windows exist. The contribution ID is stable, namespaced, and doubles as the native view
kind for commands and keybindings:

```js
const view = await workbench.registerView({
  id: "example.outline",
  title: "Outline",
  content: {
    kind: "tree",
    provider: {
      getChildren(parentId, context) {
        // context.window identifies the requesting window; parentId null is the root.
        return [];
      },
    },
  },
  placement: { location: "leftTop", visible: true },
});

await view.invalidate(null);        // every live window
await view.show();                  // every live window
await view.hide();
await view.focus();
await view[Symbol.asyncDispose]();
```

Each window owns at most one native instance. A view is a tool window that
shows in one of six slots (`leftTop`, `leftBottom`, `rightTop`, `rightBottom`,
`bottomLeft`, `bottomRight`; a slot shows one tool window at a time), never
among documents, with a stripe button on the window edge unless the user turned
stripes off. Users can drag them between slots and hide them, and remembered
user layout overrides registration defaults in later windows.
`view.setBadge("info" | "warning" | "error" | null)` paints a dot in that
severity's color on its stripe button, as the Notifications package does for
unread notices. A view
registered without `content` is a container, which holds tabs opened into it;
see `terminals.open`. Programmatic `show`/`hide`/`focus` affects live windows only and never
changes the fresh-window default. Pass a live `WindowTarget` from
`context.target.windowTarget` or `windows.*` to target one window.
`context.target.viewTarget` is the tab the command was captured on, or null
when no tab was focused.

A tool window with costly content can load it only where it is shown:

```js
await view.onDidChangeShown(async ({ window, shown }) => {
  if (shown) await load(window);
});
```

The listener is first called for each window that shows the view, so a window it
was never called for does not. A view that is not a tool window, `embedded` or
in the `emptyCenter`, rejects `ContentKindMismatch`.

### Groups, status, and actions

An item is `item` by default. A `group` is a non-activatable header that
organizes child rows: the native view fetches its children immediately. With
`collapsibleState: "none"` it shows no disclosure and keeps them visible; with
`"expanded"` or `"collapsed"` it draws a chevron and toggles on click, Enter, and
the Left and Right keys when `selectable`, keeping its expansion across
refreshes. Its title is small, uppercase, and muted by default; with
`groupStyle: "bold"` it is bold in sentence case, its rows indent under it,
and its `statusText` is a count pill that gives way to the group's actions
while they show. Items carry optional muted text under the label,
`detail`, an optional `statusText` at the row's top right, an optional plain-text
`tooltip` shown while the pointer is over the row, and a
`badge` naming a [color key](languages-and-themes.md#register-a-theme-and-define-colors), such as
`warning` or `text.muted`, optional `pills` (each `{ text, color }`, as a picker row's badge) that take the
icon's slot on a row without an icon and follow the `statusText` on one with an icon, and either kind may declare command-backed `actions`. A
contribution's own `actions` populate the frame toolbar, and
`view.setActions(actions)` replaces them in every window, including windows
opened later. A toolbar action with `toggled: true` draws pressed, so a button
can show a setting's state. An item or action may
name an [icon](languages-and-themes.md#define-icons-packs-and-associations); an action with an `icon`
renders as an icon button and shows its `label` as a tooltip.

```js
const view = await workbench.registerView({
  id: "example.changes",
  title: "Changes",
  content: {
    kind: "tree",
    provider: {
      getChildren(parentId) {
        if (parentId === null) return [{
          id: "changed", label: "Changes", collapsibleState: "none", kind: "group",
          actions: [{ label: "Stage all", command: "example.stage-all" }],
        }];
        if (parentId === "changed") return [{
          id: "src/main.rs", label: "src/main.rs", collapsibleState: "none",
          statusText: "M", badge: "warning",
          actions: [{ label: "Stage", command: "example.stage",
                      arguments: { path: "src/main.rs" } }],
        }];
        return [];
      },
    },
  },
  actions: [{ label: "Refresh", command: "example.refresh" }],
});
```

Tree content may declare `columns`, each `{ width }`, and an item fills them from
the first with its `cells`, muted texts such as an author and a date. An item's
`graph` draws its part of a graph before its content: a dot, and the lines
through the upper and the lower half of the row, each from lane to lane:

```js
{ id: "merge", label: "Merge topic", collapsibleState: "none",
  cells: ["Ada", "today"],
  graph: {
    dot: { lane: 0, color: "graph.color0" },
    above: [{ from: 0, to: 0, color: "graph.color0" }],
    below: [{ from: 0, to: 0, color: "graph.color0" },
            { from: 0, to: 1, color: "graph.color1" }],
  } }
```

An icon name that no native default or `icons.define` of the package covers
paints the question-mark fallback, so a package defines every icon it names,
including `tool.<view id>` for its tool window's stripe button.

Wherever an icon is accepted it may be an `IconRef`: a name, or `{ file: name }`
or `{ folder: name }` to get the icon a file or folder of that name gets through
the associations. Those resolve natively at paint time, show the open variant of
an expanded row, and follow pack and association changes, so a file browser
names icons without resolving them. Picker items and input completions take the
same `icon`.

Actions invoke existing registered commands. Their JSON `arguments` become the
handler's `context.arguments`, so an action retains the row identity it was
created for even after focus changes. Clicking an action never activates the
row, and the captured window is the one where the click happened. Rows remain
usable without a pointer: move the selection, press Right to enter its actions,
cycle with Up/Down, press Enter to invoke, and Escape to return.

A row action marked `multiple` takes several rows: its command always receives
an array of their `arguments`, even for one row. The context menu of several
selected rows shows only the `multiple` actions whose command all of them have.

### Load a long tree in pages

A provider with too many children to load at once answers with a `TreePage`,
`{ items, more }`, instead of an iterable. While `more` is true the tree asks
again as the end of its loaded rows comes near, with the last row's ID as
`context.after`. After an invalidation it asks from the first child, and
`context.count` says how many are loaded: answer with at least as many, so that
the rows on screen stay.

```js
getChildren(parentId, { after, count }) {
  const start = after === null ? 0 : entries.findIndex((entry) => entry.id === after) + 1;
  const end = start + Math.max(count, 200);
  return { items: entries.slice(start, end).map(row), more: end < entries.length };
}
```

A page may repeat loaded rows, which are left out, and one without a new row is
taken as the last. Speed search, `reveal`, and Home and End work on the loaded
rows.

### Activation, selection, and editing in trees

A row's `command` receives `arguments` (the row's `arguments`) and a `gesture`:
`click`, `doubleClick`, `middleClick`, `rightClick`, or `enter`. Expandable
rows toggle on click and Enter instead. A command bound to a key with
`keymaps.bind(key, command, { view })` learns the selected rows from
`workbench.treeSelection()`, which returns `{ lead, ids }`: `ids` in display
order, and the `lead`, the row the keyboard is on, which may not be selected.
With several rows selected, Enter runs the view's `openSelection` command, if it
has one, with an array of their `arguments`.
`ViewRegistration.reveal(idPath)` expands each ancestor, waiting for its
children, then selects and scrolls to the last ID.

To follow the selection, as a details pane does, listen on the registration:

```js
await view.onDidChangeSelection(async ({ window, ids }) => {
  await showDetails(window, ids); // ids is empty when no row is selected
});
```

Several members of a layout may show the same embedded view. `getChildren` and
`onDidChangeSelection` receive the `key` of the member asking or selected in,
and `invalidate` and `reveal` take one after the window.

Each window's tree reports its own selection. A selected row that a refresh
leaves out is not reported until it comes back. While the listener
runs, only the latest selection is kept for its next call.

A row's `label` may be pieces, `[{ text: "fix " }, { text: "bug", fontWeight: 700,
color: "text.accent" }]`, each with an optional `color`, `fontWeight`,
`fontStyle`, `underline`, and `strikethrough`; a selected row drops their
color. A
row may be `muted` or `bold`, be a `header`, a rounded band in `list.header.background` with room above it (unless it opens the tree), or be `loading`, which shows the running spinner in place of its icon, and an action `menuOnly` or `showOnHover`. Every
tree has speed search: typing on a focused tree highlights and jumps to
matching loaded rows.

`editLabel(id, { value, selection, validate })` turns a row's label into a text
field and `editNewItem(parentId, { icon, validate })` shows an empty temporary
row under a parent. Both resolve `accepted` with the text or `dismissed`;
`validate` returns a message to show under the field, which blocks the commit.
The bundled `@knot/explorer` package is the reference use of all of this: it
browses every root, follows the active file, and creates, renames, deletes,
copies, and moves files with only the public API.

### Dragging rows

A `draggable` row can be dragged onto a `dropTarget` row of its tree, which
runs the view's `drop` command with a `TreeDrop`:
`{ sources: [{ id, arguments }], target: { id, arguments }, copy }`, where
`copy` is true when Option was held. The command decides what the drop means and
throws to reject one it cannot do. Dragging a selected row drags the whole
selection, unless a row of it is not `draggable`: then nothing drags. Dragging
another row selects it first.

Draggable rows whose `resource` is a file can also be dropped onto the editor
area, which opens them as tabs in the pane or new split under the pointer. Those
with a `file:` resource can also be dropped onto another application, or another
Knot window, which receives the files and folders; this needs no command. It works on macOS and Wayland. The explorer moves files by
dropping them on folders and copies them with Option.

A drop on the space below the rows counts as one on the only top-level row, if
that row is a `dropTarget`. With several top-level rows it does nothing.

Files and folders dragged from another application land on the same
`dropTarget` rows when the view has a `dropFiles` command, which receives a
`TreeFileDrop`: `{ files, target: { id, arguments } }`, where `files` are
`file:` URIs. It has no `copy`, since the system reports no modifiers for these
drags. The explorer always copies them.

### Read-only generated text

Generated text is an ordinary editor on a read-only buffer, so it has selection,
copy, Find, and Vim motions. Create the buffer with `buffers.create`, replace
its whole text with `setText`, and show it in a [layout tool
window](#layout-tool-windows) or a composite view. An editor member's `follow:
true` shows the end of the buffer after each `setText`, as a log wants.

```js
const buffer = await buffers.create({ readOnly: true });
const log = await workbench.registerView({
  id: "example.log",
  title: "Log",
  content: { kind: "layout" },
  placement: { location: "bottomRight" },
});
await log.update({
  layout: { type: "column", children: [{ type: "editor", buffer, follow: true }] },
});

await buffer.setText("first line\n");
await buffer.setText("replacement text\n");
```

The editor resolves its settings in the scope of the view that holds it
(`{ view: "example.log" }`), so a package writes `editor.gutter`,
`editor.rulers`, and `editor.renderWhitespace` for it with `settings.set`;
`editor.lineNumbers` and `editor.folding` apply as well.

In any editor, holding Command (Control off macOS)
underlines the http(s) URL under the pointer and clicking opens it in the
browser; without the modifier a click places the caret.

## Open a composite view

A composite view is a center tab whose layout of child views you describe and
the user cannot rearrange. Reserve a kind with `workbench.registerComposite`,
then open instances of it; the tab belongs to your package and closes when you
close or dispose the instance or the registration, or when the package unloads.
Instances are not restored with their window.

```js
const kind = await workbench.registerComposite({ id: "example.compare" });
const [left, right] = await Promise.all([buffers.create({ text: "a\n" }), buffers.create({ text: "b\n" })]);
const instance = await kind.open({
  title: "Compare",
  icon: "git-compare",
  layout: {
    type: "row",
    children: [
      { type: "editor", key: "left", buffer: left },
      { type: "editor", key: "right", buffer: right, size: { pixels: 320 }, focused: true },
    ],
  },
  toolbar: [{ label: "Next change", icon: "arrow-down", command: "example.next" }],
});
```

The layout is a `row` or `column` of members: an `editor` on an
[extension buffer](application.md#own-a-buffer) or on a `document`, a `tree` or
`text` frame of a view registered with `embedded: true`, nested rows and
columns, and `tabs`, which show one titled member at a time. A member's `size`
is a `weight` (a share of what the `pixels` members leave, 1 by default) or
`pixels`. A `pixels` member with a `resize` name, other than the first, shows a
handle on its top edge in a column and on its left edge in a row. Dragging it
sets a height from 40 to 480 pixels or a width from 40 to 1600, remembered under
that name for the application, across restarts. `focused` names the member that
has focus on open; reselecting the tab restores the view focused last. Every
view, nested groups included, is in the
[view tree](application.md#inspect-and-change-application-state), so commands,
keymaps, and editor-driven packages such as Vim work in each editor.
An editor on a document counts the tab as a view of that document, once however
many editors show it, so closing the tab asks about unsaved changes when it is
the document's last view.

Open with `preview: true` to make the tab the center pane's preview, which the
next preview, a document's or another composite's, replaces by closing it as
closing its tab does. It becomes a regular tab when pinned, double-clicked,
moved, or edited through any document it shows, and `instance.keep()` makes it
regular. `instance.activate()` shows the tab and focuses it. `instance.target`
names the tab until it closes, in whichever pane it is, and `instance.isOpen()`
tells whether it is still open. The `workbench.previewTabs` setting turns
previews off.

Open with `beside: true` to put the tab in the pane right of the destination's
pane, splitting that pane when there is none; it overrides `preview`.

`instance.update({ title, icon, resource, layout, toolbar })` changes what the
tab shows; a field left out keeps its value. A member with a `key` that the new
layout also has, with the same buffer, document, or view, keeps its view and so
its handle, text position, history, and focus; members without a key are new
views. A column that scrolls keeps its position by its `key` too. The view that
had focus keeps it, and the layout's `focused` member takes
over when it is removed. An update that would drop the final view of a document
with unsaved changes rejects `DocumentUnsaved`.

A member of `tabs` with a `close` command has a close button, and `change` runs
when the user shows another member, with that member's `key` added to its
arguments as `choice`:

```js
{ type: "tabs",
  change: { command: "example.shown" },
  children: [
    { type: "tree", key: "all", title: "All", view: files },
    { type: "tree", key: "recent", title: "Recent", view: files,
      close: { command: "example.close", arguments: "recent" } },
  ] }
```

The `close` command takes the member out with an `update`. To show a member,
give the tabs its key as `selected` in an `update`, and leave it out of the
others, which then keep what the user picked.

The `toolbar` is a row of icon buttons. A layout tool window shows it in its
header, beside a tree's frame actions, and a composite view or popover shows it
in a bar above the layout. A button's `label` is
its tooltip, and it runs `command` with `arguments` when clicked, with the
instance's tab as the command's target and the view focused in it as its focus,
wherever focus is, so a handler finds its instance in `target.viewChain`.
`toggled` shows the button pressed (`true`, or `{ view: "<view id>" }` to follow whether
that view is shown in the window, in a layout tool window's toolbar) and `disabled` dims it and ignores clicks.
An item `{ badge: { text, color } }` is a label instead: its text in a pill
tinted with the theme color key `color`, running nothing; every badge has the same fixed width.
An update replaces the whole list, so send it again to change a button's state;
`toolbar: []` removes the buttons.

A `scrollLink` makes two editors scroll together, wherever they sit in the
layout:

```js
const hunks = (await diff(left, right)).hunks;
await instance.update({
  scrollLink: {
    first: "left",
    second: "right",
    map: hunks.map(({ old, new: updated }) => ({ first: old, second: updated })),
  },
});
```

`first` and `second` are the `key`s of two editor members, and `map` lists the
regions where their texts differ, ascending and disjoint, as `diff` returns
them. Lines between regions match one for one, and the lines of a region map
proportionally onto the other side's. Scrolling either editor, by wheel, caret,
or code, scrolls the other to match. Sending a link brings the second editor in
line with the first, so send a new map after each rediff; `scrollLink: null`
removes it. A link must name two different editors of the layout the tab shows:
`open` and `update` reject `InvalidTarget` otherwise, including an update whose
new layout lacks a key the kept link names.

A `connector` member draws the strip between two editors of the layout, with a
band from the lines of one to the lines of the other:

```js
layout: {
  type: "row",
  children: [
    { type: "editor", key: "left", buffer: left },
    {
      type: "connector",
      first: "left",
      second: "right",
      links: [{ first: { start: 3, end: 5 }, second: { start: 3, end: 8 }, color: "diff.modified.background" }],
    },
    { type: "editor", key: "right", buffer: right },
  ],
}
```

`first` and `second` are the `key`s of two different editor members, and each
link's line ranges are the lines its band spans at that editor's edge, in the
theme `color` key it is filled with. The strip follows both editors'
scrolling. It is 32 pixels wide unless `size` says otherwise, and it is not a
view: no key, focus, or node in the view tree, and not a member of `tabs`.
Links do not follow edits, so send the layout again with new links after each
rediff; the keyed editors keep their views. A connector that does not name two
different editors of its layout is a `TypeError`.

A `controls` member is a wrapping row of checkboxes, buttons, and dropdowns,
as tall as its content:

```js
{ type: "controls", items: [
  { type: "checkbox", label: "Amend", checked: false, command: "example.amend", tooltip: "Replace the last commit" },
  { type: "button", label: "Commit", primary: true, command: "example.commit", arguments: { push: false } },
] }
```

A click runs the item's `command` with `arguments`, with the tab as the
command's target and the view focused in it as its focus, as a toolbar button
does, without moving focus; it holds no state, so send the layout again to
change `checked` or `disabled`. Controls have no `key`, `size`, or `focused`
of their own, are not members of `tabs`, and do not count as a view, so a
layout still needs an editor, tree, or web view. A row puts its items at its start and its buttons at its end;
`align: "center"` gathers them all at its center.

Every checkbox, dropdown, and enabled button is a keyboard focus stop, as are
trees and framed editors. Tab and Shift+Tab move through the stops in layout
order and wrap; an unframed editor keeps Tab for editing. Space toggles a
checkbox or presses a button, Enter presses a button, and Space, Enter, or Down
opens a dropdown; a command run so has the controls row as its focus. A framed
editor holds the `field` key context, where the Knot preset binds Tab and
Shift+Tab to `layout.focus-next` and `layout.focus-previous`. A layout opens
with focus on its `focused` member, else on a control with `focused: true`,
else on its first view, else on its first control. Focus on a control stays
on the control of the same position when the layout is replaced.
A `{ type: "label", text }` item is muted text; a row of only such labels, with
icon buttons or dropdowns or not, draws as a compact header. A label may take a `size` (0.5 to 4 times interface text)
and a text style, `color`, `fontWeight`, `fontStyle`, and `underline`, so
`{ type: "label", text: "Knot", size: 3, fontWeight: 300, color: "text" }` is a
large light title. Its `text` may be `{ text }` pieces in their own style over
the label's, as a tree item's label, such as a bold name inside muted text. A piece with a `command` (and
`arguments`) draws as a link, and a click runs it as a button's does; with `options`, as a
dropdown's, a click lists them under the text and the command runs with the
chosen `choice`. With `selectable: true` the mouse selects a label's text,
which Copy copies: a drag selects, a double click a word, and a triple click
the label; a press gives the row focus. A selectable label has no links. A
`{ type: "icon", icon, size }` item draws an icon `size` logical pixels square
(8 to 512, scaled by zoom), in its own colors when it is defined with them,
as the native `knot`, Knot's application icon, is. A
button with an `icon` draws as a toolbar button, `label` being its tooltip.
A `{ type: "dropdown", label, icon, command, arguments, options }` item draws
the same way, and its click lists `options`, each `{ id, label, description?,
detail?, selected? }`, under it, as the breadcrumbs' dropdown does: typing
filters them, and choosing one runs `command` with `{ ...arguments, choice: id
}`. Its `arguments` must be an object. An `editor` member takes a `placeholder`, shown muted while its
buffer is empty, and `frame: true` to draw it as a text field (inset, in a
rounded border that shows focus). A layout view or composite kind resolves
its editor members' settings in its own scope; `openPopover` and `openZone`
take a `view` ID for theirs. `editor.gutter: false` drops the member's line
numbers, markers, and current line highlight.

## Layout tool windows

A view registered with `content: { kind: "layout" }` is a tool window that
shows a layout like a composite's, which `update` replaces:

```js
const files = await workbench.registerView({
  id: "example.files", title: "Files", embedded: true,
  content: { kind: "tree", provider },
});
const panel = await workbench.registerView({
  id: "example.panel", title: "Panel", content: { kind: "layout" },
  placement: { location: "leftTop" },
});
await panel.update({
  layout: { type: "column", children: [{ type: "tree", key: "files", view: files }, message, controls] },
  toolbar: [{ label: "Output", icon: "terminal", command: "example.output" }],
});
```

The window is empty until the first update. `update({ layout, toolbar })`
replaces what it is given, with a composite's rules for keyed members, so a
tree keeps its selection and an editor its text across updates. A click on a
control or toolbar button runs its command with the tool window as target.
`update(changes, { window })` changes one window; without a window it changes
every window and is kept for windows created later, which an update to one
window is not. `embedded` and the other content options do not apply to a
layout, and `update` on a tree view rejects `ContentKindMismatch`.
`view.focus(window, { member })` shows the tool window and focuses the editor
member with that key, instead of the view that had focus last.

## Ask the user transiently

`workbench` exposes window-local pickers, text input, and a native confirmation
prompt. Each operation captures an explicit `WindowTarget` or the
admitting command's window, so focus changes during an `await` cannot retarget
it. Results are typed: acceptance carries a value, dismissal is a normal value,
and operational failure is a host error.

```js
const picked = await workbench.showPicker({
  title: "Switch repository",
  items: [{ id: "knot", label: "knot", description: "/src/knot-editor" }],
});
if (picked.kind === "selected") await select(picked.id);

const named = await workbench.showInput({ title: "Rename", value: "knot" });
if (named.kind === "accepted") await rename(named.value);

const sure = await workbench.showConfirmation({ title: "Remove knot?" });
if (sure.kind === "confirmed") await remove();
```

Picker items are matched locally in the user's `completion.styles`, so the
complete list is supplied up front. When the rows depend on the query or are too
many to send, pass `onQuery(query)` instead of `items`, which returns the rows
for each query with the ranges to highlight:

```js
const picked = await workbench.showPicker({
  title: "Go to File",
  onQuery: async (query) => (await search(query)).map((hit) => ({
    id: hit.uri, label: hit.name, description: hit.directory, labelMatches: hit.ranges,
  })),
});
```

When rows take time to find, return an async iterable, such as an async
generator does. Each answer replaces the one before and keeps the highlighted
row and the scroll position, and the generator is closed when the query changes
or the picker settles:

```js
onQuery: async function* (query) {
  const rows = [];
  for await (const batch of find(query)) {
    rows.push(...batch.map(toRow));
    yield { rows: [...rows], footer: "Searching…" };
  }
  yield { rows, footer: `${rows.length} found` };
},
```

Pass `tabs` for scope tabs under the field. With `onQuery`, the callback
receives the active tab's ID as its second argument and runs again when the user
switches tabs. Tab and Shift+Tab switch tabs through the `picker.next-tab` and
`picker.previous-tab` commands, which `keymaps.bind(key, command, { view:
"picker" })` rebinds.

```js
const picked = await workbench.showPicker({
  title: "Search Everywhere",
  tabs: [{ id: "all", label: "All" }, { id: "files", label: "Files" }],
  onQuery: async (query, tab) => (await search(query, tab)).map(toRow),
});
```

Pass `sections` to group rows under optional headers. With `items`, each row
names its `section` (the first when omitted), rows group in the declared order,
and matching and ranking happen inside each section; a section with no match is
hidden. With `onQuery`, rows keep the order returned and a header shows wherever
the section changes; answer `{ rows, sections, footer, tab }` to bring the sections,
a line of muted text under the rows, such as a match count, and the ID of a tab to
switch to, as when a typed prefix names one (the rows are that tab's, so it asks
for nothing again). Headers can't be highlighted. A row's `badge` (`{ text,
color }`, the color a theme color key) paints an initials pill, before the
row's icon and label or after its description as the picker's `badgeSide`
(`"start"`, the default, or `"end"`) says.

```js
const picked = await workbench.showPicker({
  title: "Projects",
  sections: [{ id: "open", label: "Open" }, { id: "recent", label: "Recent" }],
  items: [
    { id: "a", label: "Alpha", section: "open", badge: { text: "AL", color: "project.color0" } },
    { id: "b", label: "Beta", section: "recent" },
  ],
});
```

Pass `actions` to offer commands on rows. Each row lists the IDs of the
actions it offers, in order, starting with its default, and shows a "→" hint.
Cmd+K, or → with the caret at the end of the query, replaces the rows with the
highlighted row's actions under a fresh query (`picker.show-actions`), and Esc
or ← on an empty query goes back to the rows with the earlier query and
highlight. Choosing an action settles the picker as `{ kind: "action", id,
action, query }` where `query` is the text the rows were filtered by, while Enter on a row is still `selected`. Cmd+Enter
(`picker.accept-alternate`) settles `{ kind: "selected", id, alternate: true }`,
which a package may treat as "open elsewhere" and others ignore. With
`acceptsQuery: true`, Cmd+Enter settles `{ kind: "query", query, toggled,
highlighted }` instead, even on an empty query or a disabled row, with the
highlighted row's ID or null. Enter settles the same way when the query is not
empty and no row matches it. Bind a key to
`picker.run-action` with `{ action }` to choose an action on the highlighted row
directly. An item with `disabled: true` is struck through and dimmed, and
accepting it does nothing while its actions still work. Because an action closes the picker, ask for any further input after
`showPicker` returns, and reopen the picker with `query` set to the earlier
text, which starts the field with it and filters the rows from the first frame.

```js
const picked = await workbench.showPicker({
  title: "Projects",
  actions: [{ id: "open", label: "Open" }, { id: "rename", label: "Rename" }],
  items: [{ id: "a", label: "Alpha", actions: ["open", "rename"] }],
});
if (picked.kind === "action" && picked.action === "rename") {
  // ask for the new name with showInput
}
```

A row with `opens: true` shows a "›" and, on Enter or → at the end of the
query, opens a list of its own in place instead of settling. `onOpen(path)`
answers it with a level, `{ title, items | onQuery, sections?, actions?, tabs? }`,
whose rows may open further levels; `path` is the IDs of the rows opened from
the top. ← on an empty query or Esc goes back with the earlier query and
highlight, and Esc at the top dismisses. Results carry the `path` of the list
the row was in (empty at the top), and `onHighlight(id, path)` reports it too.
Pass `path` to open the levels when the picker shows, so ← still climbs.

A row with `command: name` also shows a "›", needs no `onOpen`, and on Enter or
→ runs that command as a child of the picker's command. The picker the command
shows takes this one's place as the row's list, with the titles leading to it
in its trail. ← on an empty query or Esc at its top settles it `dismissed` and
returns here with the query and highlight; choosing in it settles it and closes
both, this picker settling `dismissed` once the command finishes. A command that shows no picker leaves
this one as it was. `onCommand(id, path)` runs before the command, since
accepting such a row does not settle the picker. The palette lists commands
registered with `opens` this way.

```js
const picked = await workbench.showPicker({
  title: "Repositories",
  items: [{ id: "knot", label: "knot", opens: true }],
  onOpen: (path) => ({
    title: path[0],
    items: [{ id: "pull", label: "Pull" }, { id: "branches", label: "Branches", opens: true }],
  }),
});
```

Pass `onHighlight` to preview the highlighted item as the user moves through
the list. The callback runs inside the awaiting command, one call at a time, and
undoing a preview after dismissal is the caller's job:

```js
const before = await settings.get("theme.dark");
const picked = await workbench.showPicker({
  title: "Preview",
  items,
  onHighlight: async (id) => { if (id !== null) await settings.set("theme.dark", id); },
});
if (picked.kind === "dismissed") await settings.set("theme.dark", before);
```

An input's `onChange` works the same way for its text, starting with the
initial value. Return a string to show it as a muted line under the field, or
nothing to clear it:

```js
const named = await workbench.showInput({
  title: "Port",
  onChange: (value) => (/^\d*$/.test(value) ? null : "Type digits only."),
});
```

An `onChange` may instead return `{ message?, items? }` to show a completion
list under the field; each item's `value` is the whole new field text, and you
do the filtering and ordering. Match with `completion.match` rather than your
own filter, so the list follows the user's `completion.styles` setting, and
pass its `ranges` as an item's `matches` to highlight them:

```js
const words = ["alpha", "alps", "beta"];
await workbench.showInput({
  title: "Word",
  onChange: async (value) => ({
    items: (await completion.match(value, words)).map(({ index, ranges }) => ({
      label: words[index],
      value: words[index],
      matches: ranges,
    })),
  }),
});
```

To list recently chosen items first, keep a history under a name of your
choice, which is private to the package. `history.order` puts recorded items
first, so recent items lead the empty list without outranking a better match:

```js
const items = await history.order("projects", allProjects); // by item.id
const picked = await workbench.showPicker({ title: "Projects", items });
if (picked.kind === "selected") await history.record("projects", picked.id);
```

To recall earlier entries in an input, pass `history`, the package's own list
of earlier submissions, newest first; keeping and persisting it is the
package's job:

```js
const found = await workbench.showInput({ prompt: "/", title: "Search", history: searches });
if (found.kind === "accepted") searches = [found.value, ...searches.filter((s) => s !== found.value)];
```

A `prompt` such as `":"` shows before the field and makes Backspace on an empty
field dismiss the input, as a command line does; a `placeholder` shows muted in
the empty field. Confirmation and message use the native platform prompt.

One extension transient interaction may own a window at a time. A second
request rejects `OperationInProgress`. The command palette is independent and
may be open at the same time. Window closure, extension unload, and caller
cancellation settle a pending interaction as cancellation; focus returns to the
surface that was focused before it opened.

## Show an editor bar

A bar is a non-modal strip above an editor's text, for workflows that keep the
editor usable, such as Find. Open it on an editor handle; opening the same ID
again replaces what it shows, and fields that remain keep their text.

```js
const editor = await workbench.editor(target);
await editor.openBar("find", {
  fields: [{ id: "query", placeholder: "Find" }],
  toggles: [{ id: "case", icon: "find.case", tooltip: "Match Case", active: false,
              command: { name: "editor.find-toggle-case" } }],
  message: "3 of 17",
  buttons: [{ id: "close", icon: "find.close", command: { name: "editor.find-close" } }],
});
await editor.focusBarField("find", "query", { text: "foo" });
await editor.onDidEditBar(({ bar, fields }) => search(bar, fields.query));
```

A field may carry `history`, the package's earlier entries for it, newest
first, as of the call that opened the bar. Up replaces the focused field's text
with the next older entry that starts with the text typed before recalling
began (when that text is itself an entry, from that entry on), and Down
steps back toward newer ones and finally to the typed text; each replacement is an edit that `onDidEditBar` reports. A field without
history leaves Up and Down to the text. A field's `text` is what a new field
starts with, such as a search carried over from elsewhere, without taking
focus; reopening the bar keeps the text of the fields it keeps.

A command can run before `onDidEditBar` reports the last typed text, so one that
acts on a field reads it with `barFields`.

Icons are names from `icons.define`. A click runs the command with the bar's
editor captured; flip a toggle by opening the bar again with the new `active`.
While a field has focus, bind keys with `keymaps.bind(key, command, { view:
"bar", context: "<bar id>" })`; Tab moves between fields. `buffer.find` supplies
native matching for highlights and navigation, literal or, with `regex: true`,
a Rust `regex` pattern in multi-line mode (an invalid one rejects
`InvalidQuery` with the parser's message in `details.message`); `perLine: true`
keeps at most one match per line.
`buffer.replace(query, replacement, options)` takes the same options and
replaces the matches natively in one commit (one undo step, one change
notification), expanding `$1`, `${name}` and `$$` in regex mode, with `\u` `\l`
and `\U` `\L` ... `\E` changing the case of what follows, and returns
`{ revision, count, more }`. The bundled
[`@knot/find`](../../extensions/@knot/find/) package is a complete example; the
precise contracts are in `knot/editor.d.ts` and `knot/buffers.d.ts`.

## Show a popover

A popover floats over an editor's text, anchored to a range of its lines, for
content that belongs to a spot in the text, such as a hunk's baseline. It
shows what a [composite view](#open-a-composite-view) shows, a toolbar over a
layout of editors and trees, and it does not move the text. Open
it on an editor handle; opening the same ID again updates it in place and keeps
the views of keyed members.

```js
const editor = await workbench.editor(target);
await editor.openPopover("hunk", {
  anchor: { start: 10, end: 12 },
  width: "editor",
  toolbar: [{ label: "Discard", icon: "vcs.discardHunk", command: "vcs.discard-hunk" }],
  layout: { type: "column", children: [{ type: "editor", buffer: baseline, maxLines: 8 }] },
});
await editor.onDidClosePopover(({ popover, reason }) => forget(popover, reason));
```

The popover is as wide as `width` (`"editor"`, the default, or `{ pixels }`),
never wider than the text, and as tall as its content: an editor member
as its lines up to `maxLines`, a tree up to `maxRows` (both default to 12), a
row as its tallest member, a column the sum of its members. What does not fit
beside the anchor scrolls. `pixels` in a popover are logical pixels that zoom
scales, unlike a composite's. The popover sits below the anchor's last line,
else above the first, else on the side with more room, follows the anchor as the
editor scrolls, and hides while the anchor is out of view or folded away.

Popovers do not take focus unless `focus: true`, so the editor stays usable.
While one is open, the editor holds the key context `popover:<id>`; bind keys
with `keymaps.bind(key, command, { view: "editor", context: "popover:<id>" })`.
Toolbar buttons run their command with the anchoring editor's tab as target and
that editor as `editor`, wherever focus is.

Knot closes a popover on Escape (the one with focus, else the newest), on a
click outside every popover, on any edit of the editor's buffer except one typed
into a view inside a popover, and when an edit deletes the anchor; the edit
closes all of the editor's popovers. `onDidClosePopover` on a handle reports the
ID and reason (`"escape"`, `"click"`, `"edit"`, or `"deleted"`); `closePopover`,
the editor closing, and unloading the package report nothing. To keep a popover
across an edit, open it again with the same ID. The precise contracts are in
`knot/editor.d.ts`.

## Show a zone

A zone shows the same content as a popover, a toolbar over a layout of views,
but in rows reserved between the editor's lines, so it pushes the text apart
instead of covering it: the deleted lines of a hunk, a peeked definition. Open
it on an editor handle, above a line or, with the line count, below the last
one; opening the same ID again updates it in place and keeps the views of keyed
members.

```js
const editor = await workbench.editor(target);
await editor.openZone("hunk", {
  line: 10,
  focus: true,
  toolbar: [{ label: "Discard", icon: "vcs.discardHunk", command: "vcs.discard-hunk" }],
  layout: { type: "column", children: [{ type: "editor", buffer: baseline, maxLines: 8 }] },
});
await editor.onDidCloseZone(({ zone }) => forget(zone));
```

The zone spans the text area's width, stays put when the text scrolls
sideways, and is as tall as its content (sized as a popover's) rounded up to
whole line heights and at most the viewport's, so members scroll themselves
beyond that. A wheel over it scrolls the member under the pointer when that can
scroll, else the editor. The zone holds no caret: the editor's caret steps over
its rows. Like a popover's, its views are children of the editor in the view
tree, and it takes focus only with `focus: true`. `gutter` names a theme color key for a strip the gutter draws beside the
zone, tying it to the lines it explains.

An edit does not close a zone; it follows its line, and one whose line an edit
deletes moves to the start of the edit. A click elsewhere does not close it
either. While a zone is open, the editor and the views inside the zone hold the
key context `zone:<id>`, for `keymaps.bind(key, command, { view: "editor",
context: "zone:<id>" })`. Escape in a zone's view goes to the keymap first, so a
modal package's own Escape (Vim leaving insert mode) wins; when no binding takes
it, Escape closes the zone with focus and `onDidCloseZone` reports its ID. A
package whose keymap always takes Escape binds its own key to `closeZone`.
`closeZone`, the editor closing, and unloading the package report nothing. The
precise contracts are in `knot/editor.d.ts`.

## Show a modal

A modal is a native dialog over a window, a sheet on macOS, which blocks the
window while it is open. It shows what a [popover](#show-a-popover) shows, a
toolbar over a layout, which may hold no view: a form is framed editors and
a `controls` row of checkboxes, dropdowns, and buttons, each a keyboard focus
stop.

```js
const modal = await workbench.openModal(context.target.windowTarget, {
  title: "Rename",
  width: { pixels: 420 },
  layout: {
    type: "column",
    children: [
      { type: "editor", buffer: name, key: "name", frame: true, maxLines: 1, focused: true },
      { type: "controls", items: [
        { type: "button", label: "Cancel", command: "modal.close" },
        { type: "button", label: "Rename", primary: true, command: "rename.apply" },
      ] },
    ],
  },
});
modal.onDidClose(({ reason }) => forget(reason));
await modal.update({ layout: next });
await modal.close();
```

Without `width` and `height` the dialog is the panel's width and as tall as
its content, at most its window's, and content that does not fit scrolls.
`update` replaces the title, toolbar, and layout it is given, and keyed members
keep their views. A window holds one modal, so opening a second rejects
`OperationInProgress`, and a modal opens only on the main window; another
rejects `InvalidTarget`. The modal's views are `modal` in the window's
snapshot, so `workbench.editor` takes them, and while it has focus `focusedView`
is its focused view.

Keys resolve against the focused view and the key context `modal:<id>` (`id`
defaults to a name Knot picks); workbench and global bindings do not apply,
except quitting and editing commands. Escape goes to the keymap first and,
left unclaimed, closes the modal unless `dismissable: false`. `modal.close`
closes the modal of the command's target, so a Cancel button needs no code.
`onDidClose` reports `"escape"`, `"window"`, or `"command"`; `close`, and
unloading the package, which closes its modal, report nothing. A command that
closes the modal it ran in finishes with `InvalidTarget`. The precise contracts
are in `knot/views.d.ts`.

## Show status items

Every window shows a status bar below the workbench. A package fills
it with `workbench.registerStatusItem`, which returns a handle; disposing it,
or unloading the package, removes the item.

```js
const position = await workbench.registerStatusItem("position", {
  text: "Ln 1, Col 1",
  tooltip: "Go to line",
  side: "right",
  priority: 10,
  command: { name: "editor.go-to-line" },
});
await position.update({ text: "Ln 4, Col 2", side: "right", priority: 10 });
```

An item has text, which hides it while empty and without an icon, and optionally an `icon` name
painted before the text (in the item's color), a tooltip, a command with JSON arguments that a
click runs in the window it was clicked in, and a theme color key for its
text. A `badge` of `{ text, color }` paints a small pill before the icon and the text, tinted with a
theme color key, and an item with only a badge shows. Its `placement` is the status bar (the default) or the `"toolbar"`, the row
at the top of the window; an item with only an icon makes a button. It sits on the `left` or `right` side; within a side, a higher `priority`
sits further left and equal priorities keep registration order. `update`
replaces the whole value, so pass every field each time. With
`{ window }` it sets that window's own value, which shadows the shared one
until `update(null, { window })` clears it. The latest registration of an ID
defines the item, and disposing it reveals the previous one, so personal
config can replace a bundled item by registering the same ID in `post-init`.

The `statusBar.visible` setting and the Toggle Status Bar command show or hide
the bar, and `statusBar.hiddenItems` lists IDs the bar skips. A hidden item
keeps its registration and its package keeps running. To follow the editor the
bar describes, observe `statusView` on each window, and locate it with
[`windows.findView`](application.md#inspect-and-change-application-state).

## Decorate resources

A package can color and badge any resource URI. Trees paint a decoration on
every row whose `resource` has that URI, and document tabs tint their title and
show the tooltip. A tree row with `decorationColor: "badge"` keeps its label
color and takes the color only on the badge. A row that shows something else than
its resource's current state, such as what a past commit did to a file, sets its
own `decoration`, painted in place of the resource's. Create a source, then set the
URIs it decorates:

```js
const source = await decorations.createSource();
await source.set({
  "file:///repo/src/main.rs": {
    color: "diff.modified", // a theme color key; tints the label
    badge: { text: "M" },   // or { icon: "square-dot" }
    tooltip: "Modified",
    propagate: true,        // folders above take the color
  },
  "file:///repo/old.rs": null, // removes that URI's decoration
});
await source.clear();
```

`set` changes only the URIs it names, and disposing the source, or unloading
the package, removes everything it decorated. A decoration applies in every
window. Every field is optional. A text badge is one or two characters, and an
icon badge names an icon, so a pack can restyle it. When sources overlap,
`error`, `warning`, and `info` colors win, then the most recent source.
Decorations don't touch pickers or the status bar, and tabs show no badge. The
rules are in
[Resource decorations](../architecture/semantic-ui.md#resource-decorations).

## Tell the user without interrupting

`workbench.showNotice` raises a notice: a popup card in the window it targets,
or in every window when `target` is omitted, and an entry in the notification
history that outlives the popup and the package. It resolves with the notice's
ID once the notice is recorded and does not wait for the user. A question that
needs an answer is `showConfirmation`.

```js
await workbench.showNotice({
  title: "Indexing finished",
  message: "1,204 files in the workspace.",
  severity: "info", // "info" (default), "warning", or "error"
  actions: [{ title: "Open Log", command: { name: "app.open-log" } }],
});
```

An action dispatches its command in the popup's window and closes the popup.
`markNotificationsRead`, `dismissNotification`, and `clearNotifications` change
the history, which does not persist across restarts.

With `system: true` the notice also goes to the system's notification center
while no Knot window is active, unless the user turned `notifications.system`
off. A click shows the notice's window. Use it for what the user may be waiting
for in another app, such as the failure of a slow operation.

`workbench.showMessage(text, { target? })` is for the outcome of a command the
user just ran: a one-line message in the target window, or the active one,
that replaces the window's current message and hides after `messages.timeout`
seconds. It has no severity or actions and leaves nothing in the history;
`messages.placement` moves it or turns it off. Bundled version control
packages confirm successes this way, so `off` silences them.

`workbench.observe` carries the history, so a package can mirror the notices in
its own surface; setting `notifications.popups` to false records notices without
native popups, so such a package can replace them with its own presentation.
