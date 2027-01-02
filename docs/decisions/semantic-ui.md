# Semantic UI decisions

Syntax, themes, decorations, and the native surfaces that extensions fill with
data. The [decisions index](../decisions.md) lists every topic, and the
[documentation guide](../README.md#decisions) sets the entry rules.

## Syntax highlighting

Parse natively with tree-sitter over grammars compiled into the binary, while
extensions contribute language definitions as data. Running a grammar is a
mechanic like shaping: the tree must follow every commit synchronously and
painting never calls JavaScript, while the definition is data that personal
config and packages can replace.
Grammars are vendored upstream C sources compiled by `knot-grammars` over the
`tree-sitter` crate, so no grammar crate pins the build's `cc` version; this
rather than arborium, whose whole-string highlighter has no tree editing,
old-tree reuse, chunked input, progress callback, or byte-range query. Runtime
grammar loading is D065.

LSP language IDs and nvim-treesitter's capture names mean the vocabulary a
language client needs already exists: IDs pass through unchanged and semantic
token types map onto the same names. Adopting Neovim's published capture list
lets adapted upstream queries keep their names and stops a missing leaf from
falling back to the wrong parent; Zed, Helix, and Neovim all resolve dotted
names by longest prefix. Decoration names stay outside the capture vocabulary
so a query cannot draw a diagnostic.

The 1 ms foreground budget comes from measurement. On Apple M1 Pro/macOS release
builds, a 3,500-line, 96 KiB Rust file parsed initially in 10.5 ms and reparsed
after valid typing at p50 220 µs, p99 475 µs; a 70,000-line, 1.9 MiB file parsed
in 206 ms and reparsed at p50 5.4 ms, p99 13.4 ms. Typing that leaves an unclosed
`(` forces error recovery over the rest of the file: p50 21 ms and 444 ms. A
60-line highlight query over the visible range cost about 220 µs. The budget
therefore keeps ordinary files inline and moves huge files and broken syntax off
the foreground. Injections are nested layers rather than one combined tree; a
1,400-line, 21 KiB Markdown file reparsed after typing at p50 115–150 µs. Typing
in the 50,000-line, 15,001-layer generated Markdown document cost 45 ms per key
before three choices, and at most 2.4 ms at p99 after them, as did Rust,
TypeScript, and Python files of 35,000 to 40,000 lines:

- An edit touches only the root layer, and injections apply the edits they are
  behind when read or reparsed. Editing every later layer's tree cost 1.5–3 ms
  per key and again per rebase; the profile showed it, not the parse, as the
  remaining cost.
- A foreground attempt that overran the budget makes the state skip the
  foreground until a background parse fits it. A Markdown reparse needs about
  1.7 ms, so every key paid for an attempt that could not finish. A larger
  foreground budget for Enter and closing tokens helped only files of 7,000 to
  30,000 lines and did not change typing latency.
- The gutter queries fold marks for the visible lines only. Whole-text fold
  regions on every paint were 82% of the foreground while typing, in every
  language.

Above 1 MB the root layer parses only around what editors show, because a
whole-file tree costs about 100 bytes a node, 22–47 bytes per source byte: the
10 MB fixture's tree alone was 483 MB, and the app held 736 MB with it open and
5.4 GB with the 100 MB fixture. Windowed, they need 261 MB and 632 MB and
highlight 1.2–1.3 s after launch. Holding the whole tree, as Zed does, took
14.8 s and 7.3 GB to highlight the 100 MB file; dropping highlighting above a
size, as VS Code and Sublime Text do, was rejected because these files still
deserve it ([report](../reports/performance.md#large-files)). A parse whose
error recovery nests more than 1,000 levels is rejected: an `a` typed before
the first `fn` of the 10 MB file nested the rest 140,000 levels deep, every
query walked that chain, and typing took about 635 ms a key against 48–69 ms
once such trees were refused.

The background path is cheap because snapshots share the original text and
sealed 16 KiB add-buffer chunks as `Arc<str>` and copy only the piece list. On a
29 MiB, 932k-line buffer with 9,988 pieces after 5,000 typing bursts, a snapshot
cost p50 19 µs, p99 33 µs, and streaming the whole text 0.39 ms.

Queries compile off the foreground at registration, in parallel, because
compiling every bundled query one after another takes about 1.9 s
([report](../reports/performance.md#startup)). The grammars grew the release
binary from about 74 MB to 88.5 MB and add about 28 s of parallel C compilation.

The SQL grammar stays DerekStride's. It adds 13.5 MB (+15.7%) to the stripped
release binary, and trimming its statement families only shrinks `parser.c`
from 47 MB to 36 MB at the cost of a fork patch. The polyglot grammar's ANSI
base compiles to 3.1 MB but is young and unproven. SQL moves to a wasm grammar
once runtime grammar loading (D065) lands; the queries carry over.

Each bundled language is its own package, such as `@knot/language-rust`, so its
definition and editing data change independently of the others. Packages cannot
import each other, so languages that compose one query family share a package:
TypeScript and JavaScript share the ECMAScript and JSX queries, as VS Code ships
them as one extension, and JSONC reuses JSON's query. One package per language
ID was rejected because those languages would copy their family's queries.
A package is named after its primary language ID.

Package IDs stay flat `@scope/name`, as in npm, VS Code, and Zed, rather than
gaining a nested `@knot/language/rust` form: nesting would change ID
validation, discovery, storage paths, the build, and installed identity only
to change how names look, and the `language-` prefix already groups them.

A document's language is buffer state, and an unregistered explicit ID is kept
rather than rejected, so restoration and personal config need no ordering
against package startup. Layouts record only explicit languages, so restores
detect again.

References: [core and buffers](../architecture/core-and-buffers.md#syntax-state)
and [languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages).

## Themes

Themes are contributions registered like languages, so personal config and
packages replace the bundled `@knot/themes` ones by registering the same name.
Theme files have no `extends`: each is a complete theme, a derived one spreads
`themes.get` in code and changes a few keys, and theme families are just several
registrations.

Native color keys and their defaults live in one Rust table rather than a
package, because native surfaces paint before packages start and when they fail;
the defaults are therefore also the fallback, so there are no separate fallback
themes. Theme maps stay open, so a theme can style a package that loads later
and a key nobody defines is inert, as an undefined setting is. Contributions
name color keys rather than severity tokens, so an extension can paint in its
own key and still follow every theme.

Selection is settings, so it follows the rule that later writes win. The theme
resolves at startup completion and on selection changes, not on every
registration: themes rarely change mid-session, and resolving once keeps
package load order out of what the first frame shows.

Bundled themes ship in one package rather than one per family: they are small
palettes over one shared capture mapping, and Select Theme needs one owner.
They are ports of MIT-licensed themes; Tokyo Night's light variant is enkia's
Tokyo Night Light rather than tokyonight.nvim's Day, which is Apache-2.0.

References: [semantic UI](../architecture/semantic-ui.md#themes-and-color-keys)
and [extension guide](../extension-api/languages-and-themes.md#register-a-theme-and-define-colors).

## Decoration styles

A decoration names a color key and exactly one required style, so no
contribution relies on a default that a later consumer would want changed; a
range that wants two styles is two overlapping contributions, which the store
already allows, rather than a list on one. Themes change a key's color but never
its style, because the style is what the contributor means, as a diff band or a
match highlight.

Backgrounds and line bands paint as quads behind the text rather than as
text-run backgrounds, which gpui paints over the selection and would hide it
under every match highlight; VS Code also keeps the selection readable over find
matches. Quads reuse the selection's row-span geometry, so wrapped and
right-to-left rows need nothing new. Backgrounds stop at the text so occurrence
highlights read as words, while line bands cover whole rows so diff hunks read
as blocks.

Reference: [semantic UI](../architecture/semantic-ui.md).

## View-owned editor decorations

Decorations that describe one view's caret or selection belong to that view,
not to the buffer. Find's matches and word occurrences differ between two
splits of one buffer, and a per-view set lets the editor merge them where it
already keeps key contexts and bars, so closing the view and lifecycle teardown
remove them with the rest of the view's extension state. [Semantic
UI](../architecture/semantic-ui.md#semantic-extension-ui) states the rules.

Rejected: buffer-wide sets keyed by an optional view ID, which would make the
buffer own a second catalog of live views and their closure. Gutter markers and
click actions stay buffer-only because breakpoints, diagnostics, and
version-control changes describe the document; a view scope can be added later
as a field if a consumer needs one.

## Virtual text

Virtual text is an optional field of buffer contributions and view
decorations rather than a contribution kind or provider of its own, so
revision checks, anchoring, replacement, and lifecycle teardown are the ones
those sets already have. A language client pulls hints for the viewport and
pushes them, as it does diagnostics.

Inline text takes display cells in the wrap map, the one place that already
maps a line's bytes to rows and cells, so wrapping, caret geometry, and hit
testing count it without a second column layer. The caret at its column shows
before it on either side of a range, because anchoring puts typed text there:
showing it after `before` text, as first planned, would put the caret on the
other side of the text from where typing lands.

Rejected: a pull-based inlay-hint provider (push covers the language client);
per-piece commands (the contribution's command and hover suffice); an overlay
placement, with no consumer.

Reference: [semantic UI](../architecture/semantic-ui.md#semantic-extension-ui)
and [editor views](../architecture/editor-and-languages.md#editor-views).

## Extension tree content and actions

One registration declares a frame's content kind, provider or pushed text, and
actions. Groups are tree headers rather than a second list model, so grouping,
expansion, and invalidation share one provider tree. Actions are command names
with JSON arguments over the captured-window command route, so native controls
need no parallel dispatch path. Row status names a color key rather than a
feature's change-state taxonomy, and glyphs stay out of the boundary: items and
actions name [icons](#icons).

Trees also carry what a file browser needs, generally rather than for the
explorer alone: row activation reports its gesture, rows carry their own
arguments, and `reveal` takes the ID path so the extension derives it from a URI
and no `getParent` callback exists. Speed search is in every tree and highlights
and jumps instead of filtering, as IntelliJ does, because filtering would hide
the loaded rows the user is navigating among. Inline editing reuses the shared
text field and validates through a surface callback, as VS Code does.

Long trees load in pages that continue after a row's ID, not from an offset,
which would skip or repeat rows when the provider's list changes between pages,
nor from a total with rows fetched by index, which a log read from Git cannot
give cheaply. Loaded rows are kept, so search and selection see plain rows.

Drag and drop in trees is declared per row and decided by the extension. A drop
runs the contribution's `drop` command over the captured-window route, like a
row action, rather than a second callback path, so the extension alone decides
what a drop means and rejects one it cannot do. Drops land on rows only, because
between-row positions would make every tree an ordered list. The space below the
rows is no exception: it stands for the only top-level row, and with several a
drop there is refused, as guessing the last one would put files where the user
did not choose. A row's `resource` makes the editor area a drop target that
opens it through the ordinary open path, so previews, splits, and failures need
no extension involvement.

Files from another application run a separate `dropFiles` command instead of
`drop`, whose sources are always rows, so a tree opts in to each and no handler
has to tell them apart. gpui reports no modifiers for these drags, so the
command cannot offer a choice between copy and move, and the explorer copies
because that leaves the source intact.

A `draggable` row with a `file:` resource leaves the window as a file without a
field to opt in, because its resource already says what it stands for. Other
applications are offered a copy, for the same reason the explorer copies incoming
files; offering a move on macOS would need a patched gpui. On Wayland gpui
offers both and the receiving application chooses.

Reference: [semantic UI](../architecture/semantic-ui.md#extension-trees).

## Icons

Icons are names, never glyphs, resolved in layers (override, selected pack,
defaults, fallback). `define` and `override` are separate levels because they
have different jobs: a package defining the icon for its own name must not
silently replace another package's, so a duplicate default is an error like
`defineColor`, while personal config must be able to replace any icon, so the
latest override wins. Defining at the default level lets a pack restyle every
package's icons. An unknown name paints a fallback rather than failing, as an
undefined color key does nothing.

File and folder associations are global rather than part of a pack, so a
Material-style pack registers many of them without every other pack having to
repeat the language table. Language packages define `file.<id>` rather than
carrying an icon field, which keeps language definitions free of presentation.

The native table and Lucide glyphs stay in Rust: native surfaces paint before
packages start and when they fail. Knot vendors only the Lucide glyphs it uses and
serves them from its own asset source, so no icon crate is needed.
Registrations apply live to every window instead of at startup, because a
restart-only pack would make Select Icon Pack unusable. Package-shipped asset
files, icon fonts, raster formats, and per-appearance variants are rejected for
now: SVG text and Lucide names cover the surfaces, and tinted icons already
follow the theme.

Extensions name the icon of a file or folder as `{ file }` or `{ folder }` and
the host resolves it at paint time, rather than resolving a name in JavaScript
(`icons.forFile`), which goes stale when packs or associations change and
cannot follow expansion. Open and closed forms are a lookup rule of the surface
(`name.open` before `name`), not API, so an extension never chooses between
them. VS Code resolves a theme icon from a resource the same way, and Zed's
icon themes pair collapsed and expanded directory icons.

Reference: [semantic UI](../architecture/semantic-ui.md#icons).

## Resource decorations

Packages push decorations through sources rather than answering a provider
callback. Native painting can't call JavaScript, so a VS Code-style pull
provider would still need an asynchronous native cache with invalidation, and
both sides would keep the same state. A source owns its map, so disposal and
lifecycle teardown remove exactly what it set, and sources from different
packages merge natively.

Native code decorates any row or tab that has a resource URI, instead of the
explorer alone, so the changes view and every contributed tree gain version
control and diagnostics colors without extra work, and the decorating package
stays unknown to the painter. Decorations are application-wide because a URI
means the same thing in every window.

A badge is an icon name or a short text, because Lucide has no complete letter
set and VS Code-style `M` and `U` markers are the familiar form; an icon name
resolves through the icon registry, so packs can restyle it. Tabs show no
badge, as in IntelliJ, because they already carry the icon, the dirty dot, and
the pin. A selected tree row keeps its own foreground, as in IntelliJ, so the
selection stays legible over any decoration color.
Strikethrough and faded styles, and a setting to turn folder propagation off,
are left out until a consumer needs them.

Reference: [semantic UI](../architecture/semantic-ui.md#resource-decorations).

## Extension transient interactions

Pickers, inputs, and prompts resolve with typed values, so dismissal is an
ordinary result and operational failure stays a host error. Resolving the
window from the command capture keeps an awaited picker in the window that
invoked it.

Pickers receive a complete item list and filter natively, which suits the
common case. A picker whose rows depend on the query, such as Go to File over
a large tree, supplies them through `onQuery` instead, answered per query
by a callback like highlights, and shows them unmatched: the
extension ranks, because it holds the index and the recency, and re-matching
its rows natively would reorder them. A slow source answers with an async
iterable, which native code pulls: a picker that has moved on simply stops
asking, so neither a push channel with its own cancellation nor a second
scheduler is needed. Each answer replaces the whole list instead of appending
to it, so the extension stays free to rank and to change its footer.
One native picker serves the palette,
native pickers, and extensions, so every picker inherits the same matching.
Matching uses `nucleo-matcher` rather than a hand-written scorer, because fzf's
ranking quality, with its boundary, camelCase, and path bonuses, is the part not
worth redoing; it is MPL-2.0, used unmodified as a dependency.

An input's completion items carry the whole new field text, so native code
knows no tokens, replacement ranges, or caret rules and the extension owns its
own, such as Vim's `no` and `inv` option prefixes. Tab accepts a row into the
field and Enter always submits the field (menu accept, as fish and zsh do);
Vim and Helix style cycling would make native code track a cycling state and
suppress `onChange` while it runs.

Matching styles are a native, ordered, user setting with built-in styles, as
ido and Emacs users customize, rather than JavaScript functions: a registered
function could not drive the picker, which filters natively on every
keystroke. A per-category override is deferred until a consumer needs one.
Recency is not a matcher input. It only orders equal matches, as IntelliJ
does, so it never outranks a better match; extensions own it through
`history`, a named list in their own storage, because the picker cannot know
what a package's items mean.

Highlights, queries, and input changes are pushed to the package as tasks of
its own while the command awaits the surface. Only queries overlap, with the
latest answer winning; highlights and input changes stay serial, since Go to
Line and Vim's `:` line preview from them and an older answer landing after a
newer one would show a stale preview. Keeping only the latest unread highlight
coalesces a slow callback without a queue.

Confirmations and messages reuse the native gpui prompt, which already handles
answers and focus, so a rendered dialog would add surface without behavior. One
shared `TextInput` on gpui's input-handler contract backs every field and the
palette query, so typing, IME, and clipboard have one native path.

Reference: [semantic UI](../architecture/semantic-ui.md#extension-transient-interactions).

## Editor bars

Find is a non-modal bar docked to the editor and described as data, not the
modal transient input. The editor must stay editable while the bar is open,
matches follow edits, and several bars may stack; a modal input holds the
window's single interaction slot and blocks all of that. Bars are native
presentation with extension-supplied content, like the status bar, because
painting and field editing must never wait on JavaScript: edits reach the
extension through a coalescing subscription rather than a synchronous callback.
Rendering extension-drawn bars was rejected for the same reason.

Matching and replacement are native (`buffer.find`, `buffer.replace`) rather
than JavaScript over snapshots. An extension addresses text in UTF-8 byte
offsets, and a snapshot would copy the whole buffer on every keystroke, or
ship every match's text across the protocol to replace it. Replacement
commits as one batch in one foreground step, so it is one undo step and cannot
race other edits, and a Vim substitution can use the same call. Regular
expressions use `regex-automata`'s meta regex, the engine under the `regex`
crate, because it can search a span of a larger haystack: anchors and `\b` at
a range edge see the text around it, which Find in Selection needs. Compiling
a pattern on every search was measured at 0.03 to 0.8 ms for a small buffer,
so no compiled-pattern cache exists. The workflow itself stays in the bundled
`@knot/find` package, and its highlights are per-view decorations
([view-owned editor decorations](#view-owned-editor-decorations)), so they
belong to the editor that owns the bar.

Replace is a second bar stacked under Find rather than a second field in one
bar, so each bar keeps its own fields, buttons and message, and no layout for
nested rows is needed. The Find in Selection scope is plain package state
rebased through each change's edits rather than an anchored native range,
because only the package needs to read it back; the editor paints it as a
view decoration.

References: [editor bars](../architecture/editor-and-languages.md#editor-bars),
[key routing](../architecture/commands.md#editor-bars), and
[text search](../architecture/core-and-buffers.md#text-search).

## Modals and floating windows

- **A modal is a native dialog window** (a sheet on macOS, an owned window on
  Windows, a transient dialog on Linux), as desktop apps show one, rather than
  a scrim and panel drawn in the window: the OS blocks the parent and draws
  the chrome.
- **Content is a layout**, the same as a composite or popover, with no
  dialog-specific layout or button set: buttons are a controls row and fields
  framed editors. One window holds at most one modal; nested modals and
  pickers over a modal are left out.
- **The parent window owns the modal**, its focus and key routing, so a
  modal's keys resolve against its focused member and `modal:<id>`, and only
  `Application` and editing commands pass through.
- **Every control in a layout is a focus stop**, with Tab order across
  controls, trees, and framed editors, so a modal can be a real form; an
  unframed editor keeps Tab for editing.
- **A floating window** is a native window owned by no workbench, for About
  and the configuration error, so they need no workbench to exist. It takes
  only global commands until a floating window with fields needs full
  routing.
- **Confirmations and messages stay native prompts** for now.

References: [modals](../architecture/commands.md#modals),
[floating windows](../architecture/workbench-and-lifecycle.md#windows), and
[layout fields](../architecture/commands.md#layout-fields-and-controls).

## Editor popovers

Content anchored to lines of an editor, such as a hunk's baseline or a hover,
is a floating popover described as data, not a new kind of surface. It takes
the composite layout (a toolbar over editors and trees) rather
than text and trees only, so one layout builder serves composites and popovers,
the views are ordinary views of the view tree, and Vim and other editor-driven
packages work inside them. Content that must push lines apart is an
[editor zone](#editor-zones), not a popover.

- **Several popovers per editor** over one, keyed by package and ID, because
  hover and a hunk popup are independent consumers; there is no collision
  avoidance, and a package that wants one reuses an ID.
- **Following scrolling**, hidden while the anchor is out of view, over closing
  on scroll, so the user can read context and return.
- **Popovers are children of their editor in the view tree** rather than views
  outside it, so `workbench.editor`, `focusedView`, and `parents` reach them and
  say which editor a popover belongs to.
- **`pixels` scale with zoom**, unlike composites', because a popover sizes to
  content: zooming in must not squeeze larger text into the same width.
- **Every external edit closes all of an editor's popovers** rather than an
  option, so a stale hover never lingers and the hunk popup closes on revert;
  a consumer that must survive an edit opens it again with the same ID. An edit
  typed inside a popover is exempt, since it may hold an editor on the same
  document.
- **Escape is handled before the keymap**, because a modal package such as Vim
  binds Escape in its own contexts, which would otherwise outrank it.

Reference: [editor popovers](../architecture/editor-and-languages.md#editor-popovers)
and [key routing](../architecture/commands.md#editor-popovers).

## Editor zones

Content that belongs between an editor's lines, such as a hunk's deleted lines,
reuses the popover's content and layout and differs only in placement: the
editor reserves rows for it instead of floating it.

- **Whole reserved rows**, rounded up from the content's natural height, so the
  wrap map, scrolling, folding, and edit-following stay integer-row, accepting
  up to one line of slack under the content. Pixel-height rows were rejected:
  they would touch every row-to-y conversion for no consumer's benefit. The
  zone's background is the editor's, so the slack reads as padding.
- **Placement above a line, or below the last one**, so a removal at the end of
  the file shows where its lines were; only zones take the end position.
- **A zone does not close on an edit or a click elsewhere**; it follows its
  line. The owner closes it, so a consumer such as the hunk popup decides what
  an edit means for it. This differs from popovers, which close on every
  external edit.
- **Escape goes to the keymap first**, unlike popovers, so Vim can leave insert
  mode in a zone's editor; a package's own Escape binding under the key context
  `zone:<id>` closes the zone from the text.
- **A gutter strip named by the owner** ties a zone to the lines it explains:
  without it a zone between lines read as unrelated to the gutter marks.
- **The first rows of a zone above the top line show**, where other row-count
  changes keep the top row's text in place, so opening a zone on the first
  visible line is not scrolled out of view.

Reference: [editor zones](../architecture/editor-and-languages.md#editor-zones).

## Status bar

The bar is native and its items are extension registrations, so the window owns
layout and painting while packages, including the bundled `@knot/chrome`,
decide what it says, and personal config replaces a bundled item by registering
its ID again. Values can be per window because the position and indentation an
item shows describe one window's editor. `update` replaces the whole value,
because a partial merge would need a way to clear a field and a rule for what a
window inherits from the shared value. Hiding is the `statusBar.hiddenItems`
setting rather than unregistration, so a user hides a bundled item without
stopping its package; that needed a list of strings, so settings gained a
`strings` type rather than a delimited string. A click dispatches through the
captured command target, so the pointer gets no second way to run a command.

Selection size stops counting characters past 1 MiB because counting sends the
selection to JavaScript on every change. The indentation picker follows VS
Code's actions but drops its "Indent Using Spaces" and "Indent Using Tabs",
which differ from the Convert entries only by leaving the text alone, so users
could not tell them apart. It adds a separate indent size next to the tab
display size, and the item reads `Indent: 4, Tab: 8` when they differ. A changed size never rewrites text, and reindent
is a separate action, as in Zed, Sublime Text, Emacs, Vim, and JetBrains.

Reference: [status bar](../architecture/workbench-and-lifecycle.md#status-bar).

## Breadcrumb dropdowns

A breadcrumb segment opens a native anchored popup rather than the centered
picker or a popup menu. The list belongs under the segment that was
clicked, as in VS Code, Xcode, and IntelliJ, and it needs type-to-narrow with
the shared matcher, rows that arrive after an asynchronous listing, and
nesting, which neither a menu nor a centered picker offers. Folders open
nested lists rather than expanding a tree, as IntelliJ and Xcode do, so a
list never grows taller than the window and each level keeps one query. Rows
come from `files::list` with the window's ignore policy, which dims ignored
entries instead of hiding them from a path the user is already on. The popup
state is model data with no file-specific policy, so the symbol segments hold
symbol rows in the same stack.

A layout's controls reuse the popup as a `dropdown` item whose options travel
with the layout, rather than an anchored `workbench.showPicker`. The menu then
opens with no JavaScript round trip, and the API needs no way to name the
clicked control as an anchor. An anchored picker is the generic version, to
build once a native surface needs one too.

Reference: [breadcrumbs](../architecture/editor-and-languages.md#breadcrumbs).

## Document symbols

Every surface (Go to Symbol, the outline, breadcrumb segments) reads symbols
through one asynchronous, revision-tagged read and one change notification, and
none learns where they came from. Today the source is a per-language `symbols`
query over the syntax tree. Language servers can later answer the same read,
with the tree-sitter symbols as the fallback when none serves the language, as
Emacs's imenu takes eglot's symbols when a server runs and tree-sitter's
otherwise. The provider contract is not built: nothing would serve it, and
the asynchronous, revision-tagged shape is what keeps a server from changing
consumers. A symbol is shaped like a language server's document symbol so both
sources map onto it.

Queries follow the tree-sitter tags convention (`@definition.<kind>` and
`@name`), as Helix and GitHub do, rather than a Knot-specific capture scheme, so
upstream `tags.scm` files adapt with light edits. Upstream has no Rust `impl`
blocks, so Knot's query captures them as symbols named after their type.
Kinds are one Knot list covering language servers' kinds, the tags kinds
without an equivalent, and what non-code languages need; an unknown kind fails
the query. The query runs on the foreground and is cached per revision
(36 ms on the 50,000-line benchmark, see [benchmarks](../reports/benchmarks.md)),
so consumers debounce their reads instead of the model moving the work off it.

Reference: [syntax highlighting and languages](../architecture/editor-and-languages.md),
[breadcrumbs](../architecture/editor-and-languages.md#breadcrumbs).

## Generated text surfaces

Generated output that benefits from text interaction uses ordinary buffers and
views, and controllers keep semantic identities rather than parsing displayed
text. A native search probe validated this boundary without adding feature
semantics to buffers or a second presentation model.

Documents have no generated state: cross-file search is a bundled extension over
read-only extension buffers, so no product path created a generated
document, and removing the state dropped its recovery, closure, Save, and
`DocumentInfo.kind` special cases. Interactive generated views are an
extension-facing contract rather than a native document kind: a package's
read-only buffer, whose lines carry commands, shown in a composite view.
Composites already give a center tab without persistence and with previews,
and an editor gives selection, copying, Find, and Vim motions. A separate
text-frame view kind was removed: its frame routed keys under its own view ID,
so no editor binding reached it, and a registration showed one instance shared
by every composite while each search wants its own tab. A tool window shows
generated text as a layout tool window with a following editor on a read-only
buffer, so one surface serves every placement. Actions are keyed by line rather
than anchored ranges because only the owner changes the text.

Native diagnostic reports, such as the extension startup and memory reports,
open as read-only Markdown in an editor, so they can be selected, copied, and
searched, which a bespoke window overlay could not, and it needed its own
rendering and input guards. They are tabs the window owns rather than untitled
documents, so they stay live and are not a document to save. Markdown gets
highlighting from a bundled grammar; YAML was rejected because causes
containing colons would not parse, and a dedicated grammar is too much for
developer reports.

Reference: [semantic UI](../architecture/semantic-ui.md#generated-text).

## Capability aggregation

Aggregation is feature-specific and view-owned rather than a generic framework.
Deterministic merging removes arrival-order dependence, provider-local failure
preserves other results, and stable item identities let presentation update
without restarting work or recovering semantics from labels.

Completion refilters natively over one-shot requests: providers are asked once
when a session opens, and each keystroke filters the items already held with
the picker matcher. Asking providers per keystroke would put a JavaScript round
trip in the typing path and make ranking differ between providers; an
`incomplete` answer is the escape hatch for a source that cannot list
everything up front. The words provider measured 2–3 ms per request, so the
request carries no line text and a provider reads the buffer itself.

Enter replaces the typed prefix and Tab also replaces the rest of the word
after the caret, as in VS Code's insert and replace modes, so one key does not
have to guess which the user meant. The list contract does not stream, because
a streamed multi-line suggestion needs virtual text, cancellation, and its own
accept keys; AI inline suggestions would be a separate contract rather than a
list provider that grows streaming.

Reference: [semantic UI](../architecture/semantic-ui.md#completion-ownership-and-aggregation).
