# Semantic UI and generated text

Part of the [architecture](../architecture.md). Design rationale is recorded in
[decisions](../decisions.md); deferred work lives in [roadmap](../roadmap.md).

## Boundary

Extension APIs carry native, surface-specific semantic data. gpui objects,
drawing callbacks, layout protocols, V8 values, and Rust objects do not cross
the public boundary. Native surfaces own layout and interaction; painting and
input never call JavaScript synchronously.

Native views paint their own leaf widgets: tooltips (`src/app/tooltip.rs`),
buttons and checkboxes (`src/app/view_controls.rs`), icons, and popup menus
(`src/app/popup_menu.rs`), styled like every other surface below.

## Semantic extension UI

Editor contributions follow one foreground-owned path:

```text
extension replacement set
        |
typed host request
        |
revision, range, and lifecycle validation
        |
BufferModel source replacement
        |
stable anchors and model notification
```

The request envelope supplies source identity. Replacement, explicit disposal,
buffer closure, and extension teardown remove the complete source set.
Built-ins and extensions use the same application-owned contribution registry.
Editor contributions include anchored decorations, gutter marks, and
command-backed actions. Content anchored to lines is an
[editor popover](editor-and-languages.md#editor-popovers).

Decorations may instead belong to one view. `EditorState` keeps one set per
extension lifecycle, validated like a contribution set and anchored in the
same buffer store, so edits move it and a deletion that consumes a range
removes it. Only that editor paints it: projection merges it with the
buffer's contributions in the same severity order, above buffer decorations
of equal precedence. Replacement, the view's closing, and lifecycle teardown
remove the set, as they remove key contexts. Gutter marks and click actions
stay buffer-wide. The bundled `@knot/word-highlight` package uses view sets to
paint the caret word's whole-word occurrences, or a single-line selection's
other occurrences, on each window's active editor after a settings-driven
delay.

Views paint styled text by composing each line's runs from ordered highlight
layers of line-relative `(byte range, style)` spans; a later layer overrides an
earlier one's color and font and adds its underline. Syntax sources resolve
into nvim-treesitter's standard capture names by longest dotted prefix, and the
`Theme` global maps each capture to a style. A decoration or gutter mark
names a color key instead, so a query can never draw one.

A decoration also names one style, which picks its paint path. `underline`,
`wavy`, and `text`, which colors the characters, are text-run layers, one per key, style, and font face (weight and slant) in the model's paint
order, which puts `error`, `warning`, and `info` above other keys with the
most severe on top. `background` and `line` paint as quads behind the text:
a background covers the decorated text of each visual row and stops at the
text, while a line decoration bands the whole text area across every row of
the lines it covers, blank ones included, leaving out a final line its range
only reaches at column 0. Behind the text, the cursor-line highlight paints
first, then line bands, backgrounds in the same severity order, the
selection, and the bracket match, so the selection stays readable over match
highlights. Gutter marks fill two native lanes, markers and bars, each showing the most
severe mark of a line, the latest among equals, and a click runs that
contribution's command and a hover shows the mark's plain-text `hover` message
([editor views](editor-and-languages.md#editor-views)).

### Editor annotations

The annotation lane is a third native gutter lane, left of the line numbers,
that exists only while its editor has annotations and is as wide as the longest
text, capped at 40 cells. An extension fills it per editor with
`editor.setAnnotations`: runs of whole lines, each with text, a text color, a
`background` color key that fills the run's rows, a plain-text `hover`, and a
click command. Sets are kept per extension lifecycle like view decorations,
anchored from a run's first line start to its last line end so they follow
edits, and go away with the view or the lifecycle; the latest set shows. Empty
or overlapping runs are a RangeError, and runs past the last line are cut. The
text paints once per run, held at the top of the view while the run scrolls
and pushed up by the run's end; hover and click cover every row of the run, and
a click runs the command through the line-action path without a `range`
argument. The native `gutter.annotation` key colors the text by default.

Virtual text, on a buffer contribution or a view decoration, is text that is
not in the buffer, drawn on the range's last line (leaving out a final line
the range only reaches at column 0), or inline at the range's start
(`before`) or end (`after`). Projection lists each line's texts in
contribution order, inline ones by column, those after the character before a
column first; inline text takes display cells in the editor's wrap map
([editor views](editor-and-languages.md#editor-views)). The view shapes the
others on the line's last row: end-of-line
texts a cell after the content (or the fold placeholder), then right-aligned
texts ending at the text area's edge, or following the others when the
content reaches that far. They add no column, never wrap or count toward
horizontal scrolling, and clip at the view's edge; text without a color
paints in `editor.virtualText`, and inline text sits on a chip in
`editor.virtualText.background`. A contribution with virtual text, like one
with a gutter mark, leaves its range's text unclickable: a click on the
painted text runs its command, and the bounds the view recorded at paint give
its hover tooltip.

## Themes and color keys

Native surfaces and contributions paint with color keys rather than colors.
A color definition gives a key a description and a default per appearance,
either a color or another key; native keys are defined in one table beside the
code that paints them, because native surfaces paint before packages start and
when they fail, and extensions define more in their
[manifest](extension-host.md#declarative-contributions) or through
`themes.defineColor`. A
registered theme sets values for any keys, including ones nobody has defined
yet, and styles capture names or their dotted prefixes. The native table
includes `diff.added`, `diff.modified`, and `diff.removed`, which the change
gutter and diff views share, and translucent `.background` variants of each
that diff views band lines with.

`ApplicationThemes` owns lifecycle-owned registrations, where the latest
registration of a name wins, and extension color definitions. The
`theme.mode`, `theme.dark`, and `theme.light` settings select a theme, which
resolves into the `Theme` global: each defined key takes the theme's value,
else its default for the theme's appearance, following references. An
unregistered selection resolves the defaults alone, so the native defaults are
also the fallback when the theme package fails; they match the bundled
Knot Islands Dark and Light themes, the default selection. Resolution happens once when
startup completes and again when the selection settings or, in `system` mode,
the system appearance change, or a package restarts; registering or removing a theme later takes
effect at the next of these rather than repainting mid-session.

A theme also sets the chrome's shape and weight: `Chrome` (`CHROME_KEYS` in
`theme.rs`) holds the card radius, gap, window inset, and border width, the
tab bar height, stripe width, header title weight, and accent line thickness.
Values a theme leaves out keep the Islands defaults, and each `chrome.*`
setting overrides the theme's value while it is not negative. Setting writes
repaint every window, so a flat layout needs no new theme. Every card has
a `border`-colored border; the focused pane, which stays the last focused
pane while the palette or a picker has focus, draws a `card.focusedBorder`
outline inside its edge, so a card with split panes shows which one has focus, and a
theme sets the key equal to `border` to drop the emphasis.

Notification popups paint with the `notification.*` keys: `background`,
`border`, `foreground` for the title, `description.foreground` for the
message, and the severity accents `info`, `warning`, and `error` for the icon
and countdown ring. A theme or a user override restyles the cards fully.

Native views set every other visual property from the design system in
`src/app/design_system.rs`: scales for spacing, text sizes and weights, radii,
sizes, and opacities, and per-component tokens built on them, so a piece looks
the same wherever it appears. A test in `theme.rs` fails on a literal color in
`src/app` outside the theme.

The bundled `@knot/themes` package declares the themes the native selection
defaults name and owns Select Theme. It keeps the settings it wrote in its own
storage and writes them again at start, as any settings UI does, so personal
`post-init` still overrides the choice.

## Completion ownership and aggregation

Completion providers use the same asynchronous reverse-runtime direction as
[tree providers](#extension-trees) but remain completion-specific: the
application snapshots ordered registrations, the
view-owned controller tracks provider states and merge policy, and a
native surface consumes semantic snapshots. Provider objects and request
machinery never enter surfaces, buffers, or `knot-core`.

A completion provider is a registration of the Knot-defined `completion`
[contract](extension-host.md#providers), so every registration
contributes, ordered by registration and labelled with its package. A
completion opens three ways: the user invokes it (Ctrl-Space), typing a word
character opens it once `completion.delay` milliseconds pass with no further
typing (under `completion.auto`; deleting never opens one), and typing a
trigger character opens it at once. A provider declares its trigger characters
when it serves (`completionContract.serve(provider, { triggerCharacters })`),
the registration keeps them, and a trigger character asks only the providers
that declared it, with `trigger.kind` `"character"`; the other ways ask every
provider. The window decides what typing opens, from the editor state's answer
(`completion_after_typing`), and a delayed open revalidates when its timer
fires: more typing, a selection, an open list, or a moved focus cancels it. An
editor completion invocation snapshots those registrations, the buffer revision,
the word prefix before the caret, and a view-local generation before the
application fans requests out to independent extension runtimes. The prefix and
the suffix (the word characters right after the caret) come from the editor's
word segmentation. Each request is an
ordinary provider call of `provideCompletions` with the editor's window: its
JSON argument names the document, revision, cursor, prefix, language at the
cursor, and what opened the list, and the JSON result (`{ items, incomplete? }`)
is validated against the descriptor the provider served and then parsed
into items in `knot-model`; a provider whose result violates it fails only its
own part. A provider that needs the text
reads the document's buffer itself.

An item has a label, the text to insert, and optionally a kind, a detail, and
a filter text the matcher uses in place of the label. Its row paints the
kind's icon, the label with its matched characters, and the detail muted at
the end. Each kind paints the icon named `completion.<kind>` from the
[icon table](#icons), so a pack can restyle them.

```text
completion registrations
                 |
                 v
Editor -> CompletionController -> independent extension runtimes
   |                    ^                         |
   |                    +--- validated results ---+
   |                              |
   +----- native list surface <----+
```

Responses reach a controller only while the registration and lifecycle remain
live and weak editor identity and active generation still match. A session
survives the editor's own edits and caret moves that stay inside the word it
opened on: each one updates the prefix and the followed revision, and the
controller refilters the items it already has through the shared
[matcher](../../crates/knot-model/src/matching.rs) with `completion.styles`, so a keystroke calls no
JavaScript and a response to an earlier prefix still applies. A provider whose
answer is `incomplete` is the exception: it is asked again for each new prefix,
the new answer replaces its items, and the session stays open, with the list
waiting, until it answers. Each call carries a `signal` that aborts when the
session moves on (it closes, or the provider is asked again), and the
controller drops the answer of a superseded call either way. The latency of
each answer is logged at debug level under `knot::completion`. The session
closes when the caret leaves the word, a selection appears, the buffer changes
from elsewhere, or nothing is left to show. An item whose insertion text equals
the prefix is hidden, so Enter after typing a whole word inserts a newline.
The list and its key context appear only once there is an item or a failure to
show. After the user dismisses it, typing on in that word opens no other.

The controller merges partial results deterministically
and assigns stable semantic item identities. The native list surface presents
the current immutable snapshot with picker rows and highlighted match ranges,
and tracks selection by item identity, so presentation updates never restart
provider work. While it shows, the editor holds the `completion` key context
for the list's [commands](commands.md#completion-keys). Acceptance resolves
the selected identity through the controller and replaces the prefix (Enter)
or the prefix and the suffix (Tab) as one undo step. The bundled
`@knot/words` package is one such provider: it keeps a word index per open
document, updated line by line from buffer changes, and offers the words of
the current document and of the open documents its `words.scope` allows. To a
typed trigger it answers only past `words.minLength`, where `words.auto` holds,
and never in plain text.

- Completion composition is feature-specific and independent of arrival timing.
  Filtering, ranking, and deduplication rules live in the
  [completion controller](../../crates/knot-model/src/completion.rs).
- Recoverable failure is local to one provider and request. Other candidates
  remain visible, and the provider participates again on the next invocation
  without re-registration.

The list contract does not stream: a provider answers once per request, and a
slow or streamed source such as AI inline suggestions would be a separate
Knot-defined contract shown as virtual text. Applicability, timeouts,
backpressure, commit characters, documentation panels, snippets, and richer
edits remain deferred.

## Icons

An icon is a flat dotted name (`file`, `folder.open`, `file.rust`,
`action.refresh`); contributions name icons and never carry glyphs.
`IconRegistry` in `knot-model` resolves a name to a definition, either SVG text
or a Lucide glyph name, with a color that is a theme color key, the SVG's own
colors (`original`, SVG only), or the surface's icon color. For one name the
first of these wins: an override (`icons.override`, latest wins, disposal
reveals the previous), the pack selected by the `icons.pack` setting, the
defaults, then the generic fallback icon. Defaults are the native table plus
names extensions `define`; defining a name that already has a default is a
`DuplicateIcon` error, and an unknown name paints the fallback rather than
failing. A pack (`icons.registerPack`) maps names to definitions and falls back
per name to the defaults, so it can restyle any package's icons.

The native table (`file`, `folder`, `folder.open`, `symbol`, `terminal`,
`tool.knot.explorer`, `tree.collapsed`, `tree.expanded`, `fold.reveal-above`,
`fold.reveal-below`, `fallback`) lives in Rust, as native color-key defaults do,
because native surfaces paint before packages start and when they fail. Lucide
glyphs are the Lucide SVGs Knot vendors under `assets/icons` (ISC licence) and
serves through its own asset source in `src/app/assets.rs`; the host rejects a
Lucide name outside that set when a definition registers. Registrations,
selection, and lifecycle teardown repaint every window, and icons register
during activation, before startup restores windows, so load order does not
change the first frame.

A tool's stripe button paints the icon named `tool.` plus the tool's ID, and
shows the title's initial when nothing defines it, which no bundled tool needs; the terminal button paints
`terminal`.

File icons resolve apart from the definitions. A file tries the name
`icons.associate` claims for its file name, then for its extension (longest
first, case-insensitive), then `file.<languageId>` for the detected language,
then `file`; a folder tries its claimed name and then `folder`, using the
`.open` variant of each when expanded. The first candidate that has a
definition at any level wins, so a pack that lacks an associated name never
leaves a file without an icon. Associations are global rather than per pack,
and the latest claim of a pattern wins. Each bundled `language-*` package
defines `file.<id>` with its own color key.

Wherever the API takes an icon it takes an `IconRef`: a name, or `{ file }` or
`{ folder }` holding a file or folder name. The reference resolves at paint
time through the rules above (`IconRegistry::first_defined`, `ref_definition` in
`src/app/icons.rs`), so a pack, override, or association change repaints
without the extension. Variants are a lookup rule of the surface, not API: a
surface tries `name.open` before `name` for each candidate in turn, and trees
apply it to expanded rows. Picker items and input completions carry an icon.

`AppIcon` paints a definition at the surrounding text size, so zoom needs no
extra work. Tinted icons go through gpui's `svg()`, which gpui keys by
the SVG bytes, so replacing a definition invalidates the cache without an
asset source; full-color icons go through gpui's `img()` with an SVG image.
Surfaces: tree rows and disclosure icons, document tabs and their drag labels,
tree actions, and status items.

## Resource decorations

A package decorates resource URIs with a color key, a badge, and a tooltip, and
native surfaces paint them wherever a URI is shown without knowing who
decorates or why. `DecorationRegistry` in `knot-model` holds one source per
`decorations.createSource()`; a source keeps its own map from normalized URI to
decoration, and `set` changes only the URIs it names. The application keeps one
registry for every window. Disposing a source, or tearing down its lifecycle,
removes its decorations, and any change repaints every window.

The registry keeps a resolved map rebuilt on each change, so painting a row is
one hash probe. When several sources decorate a URI, `color` and `badge` are
picked separately: `error`, `warning`, and `info` rank first, as with gutter
marks, then the most recently created source; a badge ranks by the severity of
the decoration that carries it. Tooltips from every source are joined, one per
line. A decoration with `propagate` also colors every ancestor URI of the same
scheme and authority; that color carries no badge or tooltip, ranks below a
color set directly on the ancestor, and fills in where the ancestor's own
decoration has none.

A badge is `{ icon }`, a name resolved through the [icon registry](#icons) so
packs restyle it, or `{ text }` of one or two grapheme clusters. Both paint in
the decoration's color.

Surfaces:

- **Tree rows**: every row whose `resource` is set, in every tree. The color
  tints the label, unless the row sets `decorationColor: "badge"`, and the
  badge sits after the row's `statusText`, before its own badge dot; the
  tooltip shows on hovering the row. A selected row keeps its own foreground.
  A row with a `decoration` of its own paints that one instead, the same way.
- **Document tabs**: the color tints the title and the tooltip shows on
  hovering the tab. Tabs paint no badge, and the dirty dot, the pin, preview
  italics, and the " (deleted)" suffix are unchanged. Untitled documents have no
  resource and are never decorated.

Pickers, tab drag labels, the status bar, and breadcrumbs paint no decorations.
The contract is in `knot/chrome.d.ts`; the guide is
[Decorate resources](../extension-api/ui.md#decorate-resources).

## Extension trees

Tree providers run the opposite way to editor contributions: the native view
asks and the extension answers.

```text
extension registration/invalidation
        |
TreeState request generation
        |
reverse runtime command
        |
extension getChildren callback
        |
generation and lifecycle validation
        |
native cached presentation
```

`knot_model::tree::TreeState` owns the provider, the loaded items with
per-parent loading, error, and generation, expansion, selection, reveals,
speed search, action focus, running rows, and the inline edit. Its transitions,
keys and activation included, return effects (a request for children, a selection
change, a command to run, a row to scroll to) that `TreeView` applies. The view
owns focus, scrolling, the context menu, and the inline edit's text field and
channels, and renders
and handles input from that foreground state only.
Each window owns at most one instance of a contributed view, or one for each
layout member that shows an embedded view, told apart by the member's key. The
foreground semantic bridge retains weak references to live instances, accepts
view registration before windows open, and routes invalidations and responses
to each instance. Its generation rejects responses from a replaced request.
Clicking an item focuses its tree before emitting its command. The window
routes that event after the tree update through the captured command path.

A provider may answer with a page of children and say that more follow. Drawing
a row near the end of the loaded ones asks for the page after the last, one
request per parent at a time. An invalidation replaces a page on its way, and
asks for as many rows as are loaded, so a refresh keeps the rows on screen. A
failed page leaves the loaded rows usable; clicking Retry, or pressing Down on
the last row, asks again.

The tree flattens its loaded children into rows only when the children, the
expansion, or an inline edit change (`knot_model::tree::Rows`), and rendering
shares them. The list (`tree_view/rows.rs`) then measures only the rows that differ, and the scroll position
stays on the row at the top of the screen, or on the next one left when that
row is gone. A tree scrolled to its very top stays there and shows what
arrives.

Items are ordinary content or `group` headers. A group is not activatable: its children are fetched when it first appears
and, unless it is collapsible, remain visible. A group with a `collapsibleState`
of `expanded` or `collapsed` draws a chevron and toggles like an ordinary
row, opening by its initial state only when it first appears so a refresh keeps
the user's choice. A grouped list is one provider tree rather than a second
model.
Items expose optional right-aligned status text, a badge dot in a named
color key, pills of tinted text (in the icon's slot without an icon, after
the status text with one), a key binding drawn as one chip per key, and an
[icon](#icons) with an optional color key. A label may come as pieces, each
with a color key, weight, slant, underline, and strikethrough, which a
typeahead match draws
over and a selected row keeps without their color. Groups draw as small uppercase
section titles over rows at their depth, or with `groupStyle: "bold"` as bold
sentence-case titles over indented rows, whose status text is a count pill that
hides while the group's actions show. A row's description follows its label,
a size smaller, and gives up its width first. A tree's density picks standard rows, or taller
comfortable rows for a short pick list. A row's `cells` sit in the
columns its view declares. Their width depends on the row's alone, never on its
other content, so they stay aligned, and they shrink before the rest of the row
does. A row's `graph` holds its dot and the lines of its upper and lower half,
painted over the row's full height so that they join from row to row
(`tree_view/graph.rs`). Each row's state resolves to theme keys and sizes in one table
(`tree_view/style.rs`), and a `fit` layout member sums those sizes.
Actions are labeled commands; an action with an `icon` renders as an icon
button that shows its label as a tooltip.

Frame, group, and row actions are semantic command references with JSON
arguments, never drawing callbacks. The native view renders row actions as
controls on the row, and frame actions in the header of the tool window that
shows the tree, which keeps keyboard focus. A layout tool window's toolbar
renders in the same header with the same button look,
and emits the same captured-window command event as activation, with the action
arguments instead of null; the event names the window and the tree, which
must still have focus there when it runs. A button whose command's
[condition](commands.md) is false for its target (the tree's view, the
composite's focused view, the popover's editor) paints disabled and ignores
clicks, as do a layout's controls; the tree's row menu paints the entry
disabled. Action clicks stop propagation so they cannot also activate the row. The same actions are reachable from the
keyboard by entering
an action-focus mode on the current row; keyboard navigation indexes the
rendered rows directly so scrolling stays aligned when a transient loading or
error row is present. Only a parent's first load shows a loading row. A root
invalidation keeps stale rows visible while the refetch is pending and reloads group children when the refreshed result arrives,
so selection and navigation stay usable during a refresh. Arrows and speed
search skip rows that are not `selectable`. Up on the first selectable row and
Down on the last are left unclaimed; in a layout column with continuous
navigation the window then moves focus natively to the nearest tree member in
that direction that has a row to select, and the tree it leaves selects
nothing.

A row's actions also form its context menu, a [native context
menu](commands.md#context-menus) that the tree owns, followed, for a row with a
`resource`, by the `resource` menu items whose conditions hold for that
resource's kind, unless the tree was registered with `resourceMenu: false`. Right-clicking a row selects it and opens the menu there;
`workbench.show-context-menu` (Shift+F10) opens it below the selected row, needs a
window, and is unavailable outside a focused extension tree or for a row
whose menu would be empty. When several rows are selected, both open one menu for
all of them, of the `multiple` actions whose command every row has, whose
command receives an array of their `arguments`, and, when every row has a
`resource`, of the `multiple` items of the `resource` menu. Items emit the same captured-window command event as the
row's controls. The menu takes focus, tells the window, which gives it the `Popup` focus layer,
receives the keys the keymap leaves, closes when dismissed or when it loses
focus, and focus returns to the tree on dismissal. The menu and an edit field
render inside the tree's focus subtree, and the window follows focus entering
a view without leaving the `Popup` layer, so an action runs when another view
held focus before the right click.
An action marked `menuOnly` appears in the menu and not as a row button; a
`menuOnly` frame action leads the options menu (⋮) of the tool window's
header instead of the toolbar, runs with no row, and is reached from the keyboard by
`workbench.show-tool-options`. A `toggled` action's menu entry is checked. One
marked `showOnHover` is a row button that takes no room until the row is
pointed at or selected. The tree records the pointed row and renders the button
then, rather than toggling display by hover style, which could change between
layout and paint. On a row with detail text the other buttons sit under the text.

A row's command receives how it was activated (`click`, `doubleClick`,
`middleClick`, `rightClick`, or `enter`) and the row's `arguments`. A double
click delivers `click` then `doubleClick`; an expandable row toggles on click
and Enter and runs no command; Enter on several selected rows runs the
contribution's `openSelection` command instead; `rightClick` reaches only rows without actions,
because actions move focus to the menu. Bundled trees that open tabs (the
explorer, the changes tree) preview on `click` and leave the focus in the tree,
so speed search keeps working, and open a regular tab that takes the focus on
`doubleClick` and `enter`. A command bound to a key in a view's
scope asks `workbench.treeSelection()` for the selected rows, in display order,
and the lead, the row the keyboard is on. A row's
`resource`, `{ uri, kind }` with a kind of `file` or `folder`, is the
[resource](commands.md#file-commands) of the commands invoked on the row or
while it is selected. The extension
selects rows through `ViewRegistration.reveal`, which expands each ancestor in
turn, waiting for its children, then selects and scrolls to the last ID.
`onDidChangeSelection` reports the same pair for an instance. The bridge keeps
the latest change of each instance until the listener's turn takes them, so a
slow listener skips the selections in between. The tree keeps the ID of a
selected row that a refresh left out, but reports none until the row is back.

`onDidChangeShown` reports the windows that show a tool window. Each
[application observation](extension-host.md) pass compares the windows showing
it with those its owner last took, so every way of showing or hiding one counts,
and a listener's turn takes the state as it is then.

Typing on a focused tree opens speed search: a query field drawn by the tree
that matches the loaded rows ignoring case, highlights the matched text, and
jumps to the best match without filtering rows out. Up and Down move between
matches, Enter activates, and Escape clears.

A `draggable` row drags after the usual pointer threshold, along with the other
selected rows if it is selected. Within its tree, a `dropTarget` row that is not
dragged itself highlights, expands after a hover while collapsed, and the list
scrolls near its top or bottom edge. A drop emits the
captured-window command event for the contribution's `drop` command with the
source and target rows' IDs and arguments and whether Option was held; Escape or a
drop elsewhere cancels. The space below the rows stands for the only top-level
row, which highlights; with several it takes no drops. Files dragged from
another application target the same rows when the contribution has a `dropFiles`
command, which gets their `file:` URIs and the target row. Draggable rows whose
`resource` is a file also target the editor area: the window previews the same
pane, tab bar, and split-edge targets as
[tab dragging](workbench-and-lifecycle.md) and opens the files pinned through the
ordinary open path, in that pane even when another one shows them. A split edge
splits the pane once and replaces the duplicated tab with the first document.

When the pointer of a drag with `file:` resources leaves the window, gpui turns
it into a native file drag of them, on macOS and Wayland only. Files inside a
dragged folder are left out, since the folder brings them. Another Knot window
gets it as files of another application. gpui suspends the row's drag meanwhile
and restores it when the pointer comes back to its window, where its position
then arrives as `FileDropEvent`s. These carry no modifiers, so a drop after
coming back uses Option as it was when the pointer left.

`editLabel` turns a row's label into the shared `TextInput`, and `editNewItem`
shows a temporary row at the top of a parent's children. `TreeState` decides
how the edit ends. Enter or focus loss
commits, Escape dismisses, and a `validate` message shows under the field and
blocks the commit. Validation runs as a surface callback of the owning package, so a
commit waits for the answer to the current text; focus loss while a message
shows dismisses. An empty commit of a new item dismisses.

Semantic tree state retains accessibility information. gpui exposes an
AccessKit bridge, but Knot's surfaces do not publish to it yet (D030 in the
[roadmap](../roadmap.md)).

Provider disposal follows the shared
[host lifecycle](extension-host.md#disposal-cancellation-and-teardown). Native
unregistration cancels retained requests across live surfaces. Completion removal
also removes that provider's already-completed aggregate results; other providers
retain their state. Tree invalidation acknowledges native acceptance separately
from later fetch/paint. Invalid provider results fail only their request.

The bundled `@knot/outline` package is a tree of the symbols of the editor a
window last focused, read through `documents.symbols`. Row IDs are the path of
names with the occurrence among equal siblings, so a row keeps its expansion
while the text changes. The tree loads again, and selects the innermost symbol
around the caret, once symbol changes and caret moves have rested for a moment;
activating a row moves the caret there.

The bundled `@knot/bookmarks` package keeps line bookmarks in one storage
record and follows open documents with native marks, painting each as a gutter
dot contribution. Its tool window and picker split them into the window's
current file, files under its roots, and the rest, which show the badge of
the project owning each file (the picker opens with `badgeSide: "end"`).

## Running controls

The native control that starts a command is marked running until the command's
completion resolves, however it resolves, and packages declare nothing. Controls
are grouped by owner: a tree row, a toolbar (a layout tool window's, a
composite's, an editor zone's or popover's), or a layout's controls member. While
a command started from an owner runs, its control shows a spinner in place of its
icon (a button without an icon shows one beside its label) and ignores clicks,
and the owner's other controls are disabled, a controls member's checkboxes
included. Commands from the palette, keys, or menus outside an owner show
nothing.

A row's running state is keyed by its row ID, so it survives invalidations and
ends when the command completes even if the row moved or went away. The row's
context menu is built from that state when it opens: the running entry shows the
spinner and is disabled, and the row's other entries are disabled. An entry
chosen from the menu marks the row's inline control the same way, and keyboard
action focus does not enter a running row.

## Extension transient interactions

Pickers and text prompts are window-local overlays owned by the window,
not by the extension runtime. The host operation resolves the originating
window from an explicit target or the admitted command capture, installs the
overlay on the foreground, and awaits its settled outcome. A window owns at most
one extension interaction; the palette is a separate native surface and may be
open at the same time. Native confirmation, message, and directory prompts occupy
the same slot without a rendered overlay; the folder picker normalizes and stats
its selected path through providers before delivering a URI.
A [modal](commands.md#modals) is not an interaction in this slot: it is a
layout in a native dialog window, and no picker or input opens over it.

```text
extension host request (showPicker/showInput/...)
        |
        v
window resolution (explicit target or command capture)
        |
        v
window-owned overlay + shared TextInput
        |
        v
one settled outcome (selection, acceptance, dismissal, cancellation)
```

`TextInput` is one shared single-line gpui `EntityInputHandler`: typing, IME
preedit, and clipboard flow through gpui, while the field owns caret, selection,
keyboard movement, and pointer selection. It backs both transient fields and
the command palette query, so text entry has one native path. Trees, pickers,
prompts, and the field handle keys the keymap leaves unclaimed in their own
state, which the window calls whether or not a native window shows it (see
[keymaps](commands.md#keymaps)): the field's keys first, then the picker's or
prompt's.

One native `Picker` serves the command palette, native pickers, and extension
pickers. Its `knot_model::picker::PickerSession` holds the query, the lists
and actions shown, and what keys decide, and returns effects the view applies:
events, scrolling, and the field's text and placeholder. The session's
`PickerList` matches the supplied item list
locally through the shared `knot_model::matching` matcher, ranking label matches above description
matches above an item's hidden match text, and keeps the caller's order for an
empty query and equal scores; no provider, scheduler, or event bus is added.
The panel has a search icon and the query field, whose placeholder is the
active tab's placeholder or else the picker's title, above inset, rounded rows. An extension
picker with `onHighlight` or `onQuery` reports the highlighted item and the
typed query by calling back into the package as tasks of its own while the command
awaits the picker, which settles with the chosen item
([scheduling](extension-host.md#runtime-and-scheduler-flow)):

```text
showPicker({ onHighlight, onQuery })
  showPicker ──> selected | dismissed
  native ──> onHighlight(id) | onQuery(query, tab) ──> answer (rows)
```

With `onQuery` the picker is created without rows and does no matching: each
query is passed as it changes, calls overlap, and only the answer to the
latest applies. The picker shows its rows in the order given with the supplied
ranges, and applies them only while the field, the active tab, and the
toggles still hold what was asked; otherwise they are dropped, as are answers still
pending when the picker settles. Enter on
rows that do not answer the field waits for the rows that do, freezing the
field meanwhile, and then confirms the highlighted row; the window holds the
keys typed meanwhile ([ordered delivery](commands.md#ordered-delivery)).

An `onQuery` that returns an async iterable answers one query several times.
The bootstrap keeps the iterator and replies with one answer at a time; native
code asks for the next once it has applied one, so a picker that drops an answer
also stops the iteration. A later answer keeps the highlighted row, found by its
ID, and the scroll position. A new query, an answer that switches the tab, or
settling closes the iterator, and Enter with no rows yet waits for the first
answer with some, or the last. Answers do not reach a list set aside for a row's
actions or a nested list, so an unfinished one is asked again when it returns.

A picker opens empty unless it sets `restoreQuery`; then, without a query of
its own, it reopens with the one it held when it settled, selected so typing
replaces it (`picker.restoreQuery` turns this off everywhere). The
window recalls and remembers it around the picker, keyed by the workspace's
root URIs and the picker's title, in `knot_model::picker_queries`, and the
application persists the map as the `picker_queries` record of the state
database. A window without roots remembers nothing.

A picker may show scope tabs in a strip under its field, the first active
unless `initialTab` names another.
Local rows tagged with tab IDs show only in those tabs, untagged rows in
every tab, and the active tab filters rows before matching. With `onQuery` the
active tab's ID travels with each query, and a tab change asks again like a
query change. Tab and Shift+Tab run `picker.next-tab` and
`picker.previous-tab`, bound in the native `picker` view
([keymaps](commands.md#picker-keys)); clicking a tab switches to it.

A picker with `onQuery` may show toggles, icons at the end of its field such
as match case. The IDs of those on travel with each query, and flipping one,
by a click or `picker.toggle { toggle }`, asks again. Every list a row opens
shares them.

A picker may group its rows into sections, each with an optional header.
Local rows group by their section in the declared order (a row naming none
belongs to the first), matching and ranking happen inside each section, and
tabs filter before grouping; supplied rows keep their order and get a header
wherever the section changes, and an answer may bring sections of its own,
such as one per file of a search, a footer of muted text under the rows, such as a
match count, and a tab to switch to. A section with no match shows nothing, and the
highlight skips headers. A row's badge, an initials pill tinted with a theme
color, leads its row or ends it, as the picker's `badgeSide` says.

Cmd+Enter (`picker.accept-alternate`) accepts the highlighted row of an
extension picker as `{ kind: "selected", id, alternate: true }`; a picker with
`acceptsQuery` settles it as `{ kind: "query", query, toggled, highlighted }`
instead, even with no row to accept, so a search can open its results in a
tab; Enter does too when the query is not empty and no row matches. A picker may
declare actions that its rows list by ID. Cmd+K, or → with the caret at the end
of the query, replaces the rows with the highlighted row's actions under a fresh
query, and Esc or ← on an empty query puts back the rows, query, and
highlight. Choosing an action settles the picker as `{ kind: "action", id,
action, query }`, so a package that needs more input runs it after the picker closes.
Every extension picker resolves keys through the `picker` view
([keymaps](commands.md#picker-keys)).

A row marked `opens` shows a `›` and, on Enter or → at the end of the query,
asks the owner's `onOpen(path)` for a nested list and shows it in place under a
fresh query, to any depth. The picker keeps the lists above on a stack, each
with its query, highlight, rows, and declarations, and the Cmd+K action list
sits on top of the current one. ← on an empty query or Esc pops one level and
restores it; Esc at the top level dismisses. In a nested list the search icon
is a `‹` button that pops one level, and a muted line under the field gives the
titles of the lists from the top down to the one shown (`Top › Fruit`) with `← back` at its right. The field is frozen while the
answer is pending. The owner's callback answers three kinds of asks over one
channel: rows for a query, a level to open, and the highlight, each naming the
`path` of IDs of the rows opened. A level's `onQuery` and rows are routed by that
path, so an answer for a list the user has left is dropped. Results, actions,
and highlights carry the `path` of the list they happened in, and
`PickerOptions.path` pushes levels before the picker shows. The query remembered
under `picker.restoreQuery` is the top level's.

A row with a `command` opens the picker that command shows instead of a level:
the bootstrap answers the open ask by invoking the command as a child and then
answering no level. While a picker waits for a row's list, a picker of a
command under the same root command takes the window's transient slot, and the
waiting one is kept beneath it. Stepping back from the top of the new picker
settles it and shows the one beneath, no longer waiting; settling it any other
way settles both, except that a cancelled one brings the one beneath back. A
command that shows no picker answers no level, which unfreezes the field. A
picker's outcome waits for the open asks in flight, so a row's command, a child
of the picker's command, is not cancelled by that command finishing. The
palette marks the commands registered with `opens` this way.

The bundled `@knot/search-everywhere` package builds the workbench's one navigation
picker on tabs: Search Everywhere (`workspace.search-everywhere`, optional
`{ tab }`) over All, Buffers, Files, and Actions, plus Symbols and Line when the origin
view has an editor, with Go to File and Go to Buffer (cmd-p, cmd-alt-p), the palette
command, Go to Line (`editor.go-to-line`, ctrl-G), and Go to Symbol
(`editor.go-to-symbol`, cmd-shift-o) starting it on Files, Buffers, Actions, Line,
and Symbols. Buffers lists open documents by recent activity, current
last; All lists buffers, then files that are not open buffers, then at most
eight actions once something is typed. A query of only `:N` or `:N:C` in any tab, or
`N`, `N:C`, or `N,C` in Line, moves the caret there while typing and lists
a single row with the message, switching the picker to Line from another tab (and likewise `@` to Symbols), and
deleting that prefix goes back to the tab it came from; Enter keeps the position and dismissing restores
the view. Symbols lists the origin document's symbols from `documents.symbols`
in document order, with the containing symbols as each row's description; a query
starting with `@` does so in any tab, answering with the Symbols tab so the header follows. Highlighting a symbol moves the caret to its
name, like a typed line, so Enter keeps it and dismissing restores the view.
`text:N` opens the chosen row at line N. Actions match titles
and names, show each command's binding for the origin view, and put commands
chosen there first. The package also serves its `workspace` contract, whose `files`, `buffers`,
and `actions` methods take a query and return the rows of the matching tab for
the caller's window, with plain row IDs (a file URI, a document ID, a command
name); the picker builds its tabs from the same functions.

Open Recent (`workspace.open-recent`, cmd-E, optional `{ tab }`) is a separate
picker with Search Everywhere's rows over two tabs: This Project, the recent
files under the window's roots, and All Projects, every recent file, newest
first. `workspace.open-recent-all` (cmd-shift-E) starts it on All Projects.
Files that no longer exist are dropped and forgotten. All Projects rows end
with the badge of the project owning the file, from the `projects` contract of
`@knot/projects`; without a provider they show none, and This Project rows never
do.

The matcher serves every list that filters by a typed query. Its styles
(`prefix`, `substring`, `flex`, `orderless`) are the user's ordered
`completion.styles` setting: a candidate matches if any listed style matches
it, ordered by the first style that matches, then that style's score, then the
caller's order. It is native because the picker filters on every keystroke and
native painting never calls JavaScript synchronously; extensions reach the same
matcher through `completion.match`, with UTF-16 ranges, and pass the ranges back
as an input completion's `matches` for highlighting. An input's completion
list paints with the picker's row element (`picker_row`), so both look the
same, and accepting the input reports the highlighted completion's index when
the caller's list answers the accepted text.

Native code keeps only the latest unread highlight, so a slow callback skips
intermediate items, and a settled picker wins over an unread highlight.
An input with `onChange` follows its typed value the same way,
one call at a time with later values coalesced: the message the callback
returns shows as a muted line under the field, with the completion list it
may return. Feedback applies only while the field still holds the value the
call was made for; otherwise it is dropped and the current value is sent next.
Tab accepts the highlighted completion by replacing the whole field with its
value, which runs `onChange` again; Enter always submits the field text.
An input with a `prompt` shows that fixed text before its field, outside its
value, and dismisses on Backspace in an empty field, as a command line does.
An input's `placeholder` shows in the empty field, and Tab on an empty field
copies it in as an ordinary edit, but only when no completion row is
highlighted; a picker has no Tab-to-accept, since Tab switches its tabs.
Unloading the lifecycle drops its sessions with its transients.

Settlement happens once on acceptance, dismissal, native-prompt answer, window
closure, extension unload, or caller cancellation. Window closure and unload
release the overlay and settle it as cancellation; no remembered layout or
extension state is touched. Focus returns to the previously focused surface
when the overlay closes and that surface is still live.

## Generated text

Generated output that benefits from ordinary selection, scrolling, and copying
uses a `BufferModel` rendered by `EditorView` rather than a second presentation
model. Generated text is a package's read-only
[extension buffer](extension-host.md#extension-buffers), which stays outside
document identity and persistence. Feature controllers keep semantic identities beside the buffer instead of
recovering them from displayed text, so `knot-core` and `BufferModel` carry no
feature semantics. Every application document is a user document with
persistence state.

An interactive generated view is a package's read-only buffer
([`buffers.create`](extension-host.md#extension-buffers)) shown by an editor
member of a [composite view](workbench-and-lifecycle.md#composite-views), which
gives it a center tab with preview behavior and no persistence, closure
prompt, hot exit, or Reopen Closed Tab. The package replaces the text whole
with `setText`, together with the command each line runs. The application
`Buffer` keeps those line actions beside its `BufferModel` as a
`knot_model::line_actions::LineActions` map by line, replaced with every
`setText`; only the owner changes a read-only buffer's text, so lines never
move under them. A plain click that ends without a selection on a line with an
action runs its command against the clicked view's tab, and an editor whose
caret line has one holds the native key context `lineAction`, where Enter runs
`editor.run-line-action` (see [keymaps](commands.md#keymaps)). Matches and
other marks are ordinary [contributions](#semantic-extension-ui).

A tool window shows generated text the same way: a [layout tool
window](workbench-and-lifecycle.md#layout-tool-windows) with one editor member
on a read-only buffer. An editor member's `follow` shows the end of the buffer
after each replacement of its text, as a log wants. There is no separate
text-frame view kind, so every generated text is an ordinary editor with
selection, Find, and Vim motions.

The extension startup and memory reports are native generated text: a composite
tab the window owns, with one editor member on a read-only Markdown buffer, and
no lifecycle behind it. Each window keeps at most one tab per report, and
showing a report focuses its open tab. The startup report replaces its text as
the retained report changes; the memory report's Refresh toolbar button runs a
native command that re-reads the heap statistics.
