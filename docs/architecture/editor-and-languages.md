# Editor and languages

Part of the [architecture](../architecture.md). [Decisions](../decisions.md)
records rationale; deferred work lives in the [roadmap](../roadmap.md).

## Editor views

An editor is two entities in `src/app/editor/` over plain state in
`knot-model` (`crates/knot-model/src/editor.rs`). `EditorState` holds one
presentation's state: cursor and selection, scroll and the viewport in rows,
wrapping, folds, IME preedit, key contexts, the caret shape, its own
decorations ([semantic UI](semantic-ui.md#semantic-extension-ui)), and its
completion controller, and it runs the native editing and movement commands
without a window or runtime. Each operation takes the buffer model it reads
or edits; the editor follows the settings its owner resolves for it and
queues clipboard writes and document setting changes as effects, and paste
receives the clipboard's text. A language can shape that text: when an
`paste(languageId)` contract is served for the language at the
selection start, the paste command awaits its `providePaste` answer and
applies it only if the revision and selection are unchanged, else it pastes
the clipboard text; a language without a provider pastes synchronously. `Editor.preparePaste` runs the same lookup for any range and returns the text without editing, as Vim's visual put uses it. The `Editor` entity wraps the state: before
each operation it resolves the settings for the editor's scope, then runs the
effects, notifies the buffer when its text changed, and notifies itself; it
also follows buffer changes and keeps the in-flight completion requests. The
`EditorView` renders it: it owns focus, painting, pointer gestures,
the platform input handler, shaped hit testing, and horizontal scrolling, and
each layout tells the editor its viewport height in rows and its wrap width in
cells. A document tab's presentation owns the view, which owns its editor; commands, editor
handles, and completion reach the `Editor`. Multiple editors share a model
while retaining independent presentation state. Completion ownership is
detailed in [semantic UI](semantic-ui.md#completion-ownership-and-aggregation).

A right-click in the editor moves the caret to the click unless it lands in
the selection (`EditorState::place_for_context_menu`), and the window then
opens the `content` menu ([context menus](commands.md#context-menus)); the
gutter has none.

Holding the link modifier (Command on macOS, Control elsewhere) over the text
underlines the http(s) URL under the pointer, and a click with it opens the URL
in the platform browser instead of placing the caret. `knot-model`'s `links`
finds URLs in one line of text, computed for the hovered line only, and the
terminal uses the same scan over its frame; the view's opener is replaceable so
tests observe it.

File paths and locations (`path:line:col`, stack frames, `file:` URIs) are links
too, through `knot-model`'s `file_links` as in the terminal, but bare relative
paths also count. A candidate becomes a link only once it resolves, in the
background and only under the pointer, to an existing file: against the
document's folder, then the window's workspace folders, then the file index
(`KnotWindow::editor_file_search`). The result is kept for its line and buffer
revision. A click opens the file at its position in the window's center, or
lists several matches under the pointer. `editor.open-link` does the same for
the URL or location under the caret, and `editor.open-link-externally` hands the
URL, or the file's `file:` URI, to the system; neither has a default binding, and vim's `gf` and `gx` run them.

A view keeps no copy of the text. It reads the lines it paints, measures, or
edits from the model, and converts positions, including the platform's
document-wide UTF-16 offsets, through the buffer's line lookups, so editing cost
does not grow with document size. A test guards that editing, navigation, IME,
scrolling, and painting never read the whole document.

Movement and deletion respect grapheme boundaries, and vertical movement
keeps the display cell it started from, counted with `unicode-width` and
expanded tabs, across shorter lines. Words are Unicode word segments split at VS
Code's default word separators, so each run of separators such as `.` or `::`
is its own unit; word movement stops at the edges of words and separator runs,
and double-click selects one. `Buffer.wordAt` returns the segment at an offset,
preferring a word that ends there, so extensions use the same units. Dragging after a double- or triple-click keeps
the clicked word or line selected and extends by that unit in either
direction. Text,
selection, caret, hit testing, and IME bounds share one shaping projection and
horizontal offset. The caret never sits inside a `\r\n` terminator, and
inserted newlines from typing, paste, and IME take the buffer's line ending.
Editing/navigation reveal the caret; wheel scrolling may move away from it, up
to the widest line shaped since the text last changed. Vertically it scrolls
until the last row is the first visible one, or only to the bottom edge when
`editor.scrollBeyondLastLine` resolves false. Clipboard operations use
source text; expanded tabs are only a rendering projection. Tab stops follow
`editor.tabSize`, which the view resolves while laying out for its scope: its
document's effective language and the `editor` view kind. Views observe the settings store and repaint on any
change. Text size is `font.size` in the same scope times the zoom factor, and
line height is the font's ascent plus descent times `font.lineHeight`, rounded
up to whole physical pixels, with the baseline centered in the row; a size or
line-height change keeps the top line in place. The font (`font.family`,
`font.fallbacks`, `font.weight`, `font.lineHeight`, `font.ligatures`,
`font.features`) resolves in the same scope into
[`FontSettings`](../../crates/knot-model/src/typography.rs), which
[typography](../../src/app/typography.rs) turns into a gpui font; the gutter and
text inputs use it too, and text inputs read the unscoped values.

With `editor.softWrap` resolved true for its scope, a view lays each line out
as rows that fit the text area, measured in monospace cells rather than shaped
(`crates/knot-model/src/editor/wrap.rs`). Every geometry path counts rows: scrolling and
clamping, painting, the caret, selections, hit testing, IME bounds, the
completion popup, and the gutter, which shows a line's number and marker on
its first row. Each row is shaped as its own slice of the line, and nothing
scrolls sideways while wrapping. The view rewraps only the lines the model
reports changed since it last followed it
([core and buffers](core-and-buffers.md#application-buffer-ownership)), within
a line changed in place from the last row the edit can move until the rows
meet the old ones again, and
every line when the width, text size, zoom, or tab size changes, keeping the
top row's text at the top. A caret at an offset where a row breaks shows at
the start of the next row. Toggle Soft Wrap writes the opposite of the
resolved value scoped to the view's document, so every view of the document
follows and the value ends with it; a view without a document reports the
command unavailable.

With `editor.renderWhitespace` (`none`, `selection`, `trailing`, `all`, each
showing what the previous one shows) a view paints dimmed marks over the spaces
and tabs of its rows, trailing ones in red, in the `editor.whitespace` colors;
the model picks the marked characters per row and the text's shaping does not
change. Toggle Render Whitespace writes `all` when the resolved value is `none`
and `none` otherwise, scoped to the view's document like Toggle Soft Wrap.

Inline virtual text takes display cells among a line's characters. The
editor hands each line's texts to the wrap map as inlays (byte column, cells,
and the side they stick to), and the wrap map keeps them beside the breaks
they were wrapped with: a line without inlays costs nothing, an edit drops the
inlays of the lines it changed until projection sets them again, and a change
to a line's inlays rewraps that line whole. An inlay before a character wraps
with it and one after a character stays on its row. Row geometry (the caret's
display cell, and the caret position nearest a cell for vertical moves) counts
the inlays on the row, and the caret at an inlay's column shows before it,
where anchoring puts typed text, so it never rests inside one. The view
shapes each row with its inline texts spliced among its bytes, in their own
runs (`ShownRow`), and maps a byte column to the shown text on one side of
the inline text there: before it for the caret and a span's end, past it for
a span's start, so selections, decoration fills, and bracket matches leave
it uncovered at their edges. A click on inline text places the caret at its
column.

Without wrapping, a line longer than 10,000 bytes (`SHOWN_LINE_LEN`) shows only
its first 10,000, as VS Code stops rendering a line; soft wrap shows the rest.
The cap applies to the row a view shows (`EditorState::shown_row`), so
painting, the caret, selections, and hit testing stay bounded, while editing
and movement keep the whole line; a caret past the cap shows at the shown
text's end. Painting and geometry read and highlight only the bytes of each
row, and editors report those bytes as what they show.

Up, Down, Page Up and Down, Home, smart Home, and End move and select by row,
keeping the caret's display cell across rows; End on a row that does not end its line
stops before its last character, whose end shows on the next row. Each has a
`-logical` twin, such as `editor.move-up-logical`, that moves by buffer lines
and, for vertical movement, lands on the target line's first row. Without
wrapping the two agree. The macOS preset binds Cocoa's ctrl-A and ctrl-E to
the twins, as they reach a paragraph's edges; other keys use the row
commands. A view's own edit
refreshes its derived state synchronously before resolving the resulting caret.
Other views update through their persistent positions.

Extension commands captured in a document editor reach it through an editor
handle ([commands](commands.md#extension-execution)) that reads and moves its
selection and saves and restores its view state. Moving the selection ends
the typing undo group as other caret moves do; a centered reveal recenters
the caret's row only when it lies outside the viewport and otherwise behaves
like ordinary movement, an always-centering reveal centers it regardless, and
top and bottom reveals always align the caret's line with that edge: a top
reveal shows a line's first row and a bottom reveal its last. The handle
counts rows: it reports the first row wholly visible in the last layout and
how many are, which may lag a scroll by a frame, scrolls by rows without
moving the caret or asking the next paint to reveal it, and maps a document row
to its buffer line and start column and a line and byte column to its row. Without wrapping,
rows and lines coincide. Go to Line is the Line tab of the bundled
`@knot/search-everywhere` picker, built on that handle and bound to ctrl-G in
the Knot preset.

Editing commands such as Enter, indent and outdent, comment toggling, and the
line commands compute every edit first and commit them as one batch that
records the view's selection before and after, so each command is one undo
step that restores the selection it started from. Commands that act on lines
take every line the selection touches, except a last line it reaches only at
column 0. The indentation unit is `editor.indentSize` columns, spelled with
spaces or, per `editor.insertSpaces`, a tab per `editor.tabSize` columns and
spaces for the rest, resolved in the view's scope, which includes its document:
a document entering the collection from a resource, unless `editor.detectIndentation` is off in its scope, writes the style and the
space width (`editor.tabSize`) its leading lines show as its own
document-scoped values, each only when clear, and any later write to that scope
replaces them. Detect Indentation from Content detects again, dropping the
document's own values when the text shows nothing clear. The two Convert
Indentation commands rewrite every line's leading whitespace at the same widths
as one undo step and write the same value; they never change how deep a line is
indented. Reindent Buffer recomputes every line from the language's indent query,
at `editor.indentSize` per level, and Reindent Selected Lines only the
selection. Backspace in leading whitespace ending in spaces deletes those
spaces back to the previous level. Comment
toggling reads the editing data of the language at the selection start,
including an injected one such as a Markdown code fence's
([languages](#syntax-highlighting-and-languages)).

Enter commits the line break with the indentation before the caret, then the
view keeps a request to indent the new line from the language's indent query
([languages](#syntax-highlighting-and-languages)). The request
applies once the syntax tree is a parse of the text at the same revision,
right after the commit when the foreground parse finishes within its budget,
otherwise when a background parse does, and any later commit drops it. The
correction joins Enter's undo step through the model's amend of the last
history entry. Between a bracket pair whose `newline` flag is set, Enter opens
a middle line, indented from the query or one unit deeper, with the closer
below at the opening line's indentation; on a line holding only whitespace,
Enter clears it. Typing that completes a closing or branching capture at the
start of a line's content, such as `}` or Python's `else:`, outdents the line
the same way within the typing group, never indenting it further; composition
and paste never reindent. Reindent Selected Lines applies the query to the
selected lines as one step, and Reindent Buffer to every line.

Brackets follow VS Code's language-defined behavior, read from the bracket
pairs of the language at the caret
([languages](#syntax-highlighting-and-languages)). With the
caret next to a bracket, the view paints it and its partner in
`editor.bracketMatch`, caching the match per syntax generation and caret so
painting walks no tree; the bracket before the caret wins. Jump to Matching
Bracket moves before the partner, or before the closer of the innermost pair
around the caret. Typing an opener over a selection wraps it, as one undo
step, and keeps the inner text selected. Typing an opener without a
selection inserts its closer in the same typing commit when the pair
auto-closes, the next character is whitespace, the line end, or in
`autoCloseBefore`, the caret is not in a string or comment the pair lists in
`notIn`, and, for quotes, no word character precedes it. The view tracks
each pair it closed as an anchored range while the caret stays between
opener and closer: typing the tracked closer steps over it and Backspace
between the empty pair deletes both. Leaving the pair, selecting, or text
that no longer holds the pair drops the tracking, after which closers are
ordinary text. Composition never closes or wraps. `editor.autoClosingBrackets`
and `editor.autoSurround`, resolved for the view's scope, turn the two off.

The gutter left of the text is an ordered row of native lanes: extension
markers, line numbers, a bar lane, then folds. The view lays the lanes out before
each paint, so text bounds, hit testing, and painting read one layout. The
marker lane and the narrow bar lane have fixed widths that stay reserved, so
text never shifts when a mark appears; the marker lane shows `dot` marks, and
the bar lane shows `bar` marks over every row of their lines and `deletion`
wedges on the boundary above a line, or below the last line at the end of a
text. Each lane shows one mark per line and hidden lines paint nothing. The number lane fits the digits of the line count and is absent when
`editor.lineNumbers`, resolved for the view's scope, is `"off"`. Relative
numbers count from the caret's line, which shows its absolute number, and the
caret line's number paints in `editor.lineNumber.active`. As VS Code's default
does, the caret's line paints `editor.lineHighlight` across the text area
while nothing is selected, focused or not. A view draws a one-pixel
`editor.ruler` guide behind the text at each column of `editor.rulers`; a column is measured in monospace cells from
the text area's left edge, so it follows zoom and horizontal scroll and ignores
wrapping. Each lane handles its own pointer:
a number click selects its line with the line break, shift-click extends from
the selection's anchor, and dragging extends by lines; a click on a marker or bar
runs the command of the mark painted there, an inline contribution's text click
does too, and none of them selects. A marked row whose mark has a `hover`
message gets an invisible tooltip element over its lane cell, beside the text
element, so the gutter's own pointer handling is untouched. The click reaches the product as
`EditorContributionAction`, which runs the command against the clicked tab with
the contribution's current `range` added to its arguments; a fold-lane click
toggles the fold or region starting on that line, Alt-click also its nested
ones, and never selects. The fold lane draws chevrons on foldable lines while
the pointer is over the gutter, or always when `editor.showFoldingControls` is
`"always"`, and always one on a collapsed fold's line; `editor.folding`, resolved
for the view's scope, turns the lane off. The lane asks only for the lines in
view, which query just the layers reaching them, so painting costs the same
in any file size. Documents always
have the gutter, while an extension editor member shows it unless `editor.gutter` is false
in the scope of the view that holds it.
A view without a gutter and a terminal leave a small inset before the text.
Editors, terminals, dropdowns, pickers, and input completion lists draw a thin
overlay scrollbar at the right edge for as long as the content overflows.

A view can show read-only blocks above buffer lines, as `EditorState::set_blocks`
takes them: each block line carries its text, syntax highlights, and a
decoration key that bands the row, and wraps with the editor. Block rows are
the counterpart of folds' zero-row lines: rows in the wrap map that belong to no
buffer line. They count in the rows and scroll like any other, hide with a
folded anchor line, and follow their line through edits. They hold no caret:
`position` reports a block row as the first row of the line below, vertical
moves step over them, and a point on one is the start of that line.

An extension sets block rows as `{ line, source, lines, color }`: the editor
entity reads the lines and their syntax highlights from the source buffer and
sets them as blocks beside the application's own. It observes each source, so
the rows read again when its text or syntax changes. They are per lifecycle and
view, and teardown clears them.

A view folds line regions, which stay per view. A collapsed fold keeps its
first line visible, with an `editor.foldPlaceholder` `…` after it, and gives
its other lines no rows: the wrap map treats hidden lines as zero-row lines, so
the viewport, scrolling, row queries, and painting count only visible rows.
Each fold is an anchored byte range from the first line's start to the last
line's content end, so edits keep it over its text, and one left with fewer
than two lines is dropped. Folds may nest, and the hidden lines are their
union. The caret never rests in hidden lines: vertical and horizontal moves
step over a fold, folding moves a caret inside it to the first line, selecting
a fold's first line by pointer selects the whole fold, line commands take a
collapsed fold's lines with its first line, and anything that puts the caret
in hidden lines (Go to Line, an extension's `setSelection`, undo) expands the
folds hiding it; clicking a fold's placeholder expands it. The Fold, Unfold, Toggle Fold, Fold All, and Unfold All
commands act on the [regions](#syntax-highlighting-and-languages)
the language offers; Fold collapses the innermost uncollapsed region that
starts on the caret's line or encloses it. Extensions fold exact line ranges
through the [editor handle](../extension-api/commands-and-keys.md#register-a-command).

A hidden fold hides every line of its range, the first included, and the wrap
map gives the whole run one row, a gap that belongs to no line (its position
is the first row below it). The row paints natively: a band with a reveal
above button, a reveal below button, and a label, `⋯ N hidden lines`, that
reveals all, using the `fold.reveal-above` and `fold.reveal-below` icons.
Each button highlights under the pointer and has a tooltip. A fold at the start of the text has no reveal above,
and one at the end none below. Revealing shrinks the fold from that end by
`editor.foldRevealLines` lines, and the fold goes once none stay hidden. A
hidden fold is never recorded in view state, `Unfold All` removes it, and
line commands leave its lines alone; otherwise it follows the rules above,
with the caret moving to the line before it (after it at the start of the
text).

Restorable view state is the anchor and caret as byte offsets, the start of the
top visible row as a byte offset, and horizontal scroll in pixels. Applying it
clamps each offset to the current text and snaps back to a character boundary,
so a changed or shorter file never yields an invalid position, and keeps the
restored scroll instead of revealing the caret; a state restored before the
view first wraps its lines keeps its row once they wrap. It also records the
collapsed folds as byte ranges, from the first line's start to the last line's
content end; restoring replaces the view's folds with them, clamped to the text
and dropped once they span fewer than two lines. The editor handle's view state
carries no folds and leaves them as they are. Zoom is application state and
wrapping follows settings, so neither is recorded. Besides window layouts and
Reopen Closed Tab, a [per-file memory](workbench-and-lifecycle.md#file-view-state-memory)
restores it when a file opens.

An editor also takes a caret shape (`bar`, `block`, or `underline`) from an
extension, kept per lifecycle like
[key contexts](commands.md#key-contexts): the latest set wins, clearing
reveals the previous one, and teardown clears its own. A block or underline
covers the character under the caret, with a half-line width at the end of a
line; the shape is presentation state and never recorded.

### Editor bars

An editor can show non-modal strips above its text, such as Find. An extension
describes a bar as data: text fields with placeholders, toggles and buttons
(an icon, a tooltip, and a command; a toggle also an `active` state), and a
message line. A bar belongs to its opening lifecycle and an extension-chosen
ID per editor; opening the same ID again replaces what it shows, keeping the
text of fields that remain, and bars stack in the order they were opened. Bar
state and field focus are `EditorState` data in
`crates/knot-model/src/editor/bars.rs`; the `Editor` entity keeps a
`TextInput` per field, and `EditorView` paints the bars and moves the window's
focus between a field and the text. Bars are presentation state: layouts never
record them, and they close with their editor or their lifecycle. Clicking the
text focuses it and leaves the bars open.

A user edit of a field reaches the owner through `onDidEditBar`, coalesced
like selection notifications, and text the extension sets through
`focusBarField` is not reported. A toggle or button click dispatches its
command through the window with the bar's editor captured, deferred
until the click has finished with its views; an extension flips a toggle by
opening the bar again. [Commands](commands.md#editor-bars) covers key routing
while a field has focus. The bundled `@knot/find` package is the first user.
It stacks a `replace` bar beneath its `find` bar when `editor.replace` opens
both; Enter there replaces the selected match, when the selection is one, and
selects the next, and Replace All commits every match as one undo step with
the native `replace`. Escape in either closes both. An invalid pattern shows the
parser's message in the find bar.
Find in Selection is per editor: it limits highlights, stepping and Replace All
to the selection (the caret's line without one; a multi-line selection turns it
on when Find opens). The package rebases that range through each change and
drops it when an edit deletes all of it or the bar closes; the range is painted
in `editor.findScope` beneath the matches.
Its highlights are the editor's own decorations
([semantic UI](semantic-ui.md#semantic-extension-ui)) in `editor.findMatch` and
`editor.findMatchCurrent`, capped at 1,000 matches, and it finds matches with
the buffer's native `find` ([core and buffers](core-and-buffers.md#text-search)).
Because the decorations belong to the view, each split of a buffer shows only
its own bar's matches.

### Breadcrumbs

An editor a window's tab presents shows a strip of path segments above its
bars and text when its document has a resource a registered filesystem
provider can list. `breadcrumbs.visible` and Toggle Breadcrumbs show or hide
it everywhere. The segments are `knot_model::breadcrumbs::segments`: the
innermost workspace root containing the file, named by its folder, then each
folder, then the file; outside every root they run from `~` under the home
directory and from the authority's `/` otherwise. `EditorView` derives them
from the document and the window's roots, which the workbench hands its
editors, each time it lays out, so renames, moves, and root changes need no
bookkeeping. A strip too narrow for the path drops its leading segments and
keeps the file's. After the file's segment come the names of the symbols
around the caret, outermost first (`breadcrumbs::symbol_chain`). `EditorView`
reads the document's symbols 150 ms after a change and keeps the last ones
until it has newer, so the strip does not flicker while a parse runs. Painting
never calls JavaScript, and the colors are the `breadcrumbs.*` keys. Each
segment has an icon before its label (a folder's, the file's, or the symbol
kind's) unless `breadcrumbs.icons` is off.

Clicking a segment opens a dropdown under it, owned by the window
(`src/app/product/dropdown.rs`, which also lists a controls dropdown's
choices as `Choice` rows), listing the segment's folder, or for the
file's segment the file's siblings with the file selected. Folders come first,
then files, each sorted by name with the icon registry's icons; the window's
ignore policy hides entries and the dropdown dims ignored ones. The list is
`knot_model::popup_list::PopupStack`, a stack of
`ListPopup` lists: each holds rows, selection, a query that narrows them
through the shared matcher, and the generation of the listing it awaits, so a
result applies only to a list that is still open. The window reads each folder
with `files::list` off the foreground and shows a message row when it fails.
Right, Enter, or a click on a folder row opens that folder as a nested list
beside the row, on the left when the right has no room, and closes the lists
after the one clicked; the parent keeps its rows and its opened row selected.
The query and the keys act on the innermost list. Left closes it, and Escape
clears its query and then closes it, the last one ending the dropdown. While
the dropdown is open the window's focus layer is `Focus::Popup`: typing
narrows the rows and Up and Down move. A click outside every list or a blur
closes all of them. Enter or a click on a file opens it in the editor's pane
through the open path, as a preview when preview tabs are on; Shift+Enter
opens it in a split to the right. Closing returns focus to the editor.

A symbol segment's dropdown is a `ListPopup` of the symbols sharing its parent,
in document order, with the segment's symbol selected. Right opens the children
of a symbol that has them; Enter or a click jumps the caret to the symbol's
name and returns focus to the editor.

Jump to Breadcrumbs (`workbench.jump-to-breadcrumbs`, Alt+Home in the Knot
preset while an editor has focus) opens the file segment's dropdown on the
captured tab's editor. The editor builds the same request a click does, with
an anchor per segment: under the segment, or at the top of the editor when the
strip is hidden or has dropped the segment. At the outermost list, Left, and
Right on a row that does not nest, replace the dropdown with the previous or
next segment's, symbol segments included.

### Editor popovers

An editor can float popovers over its text, anchored to a range of its lines.
An extension describes one as data, with the content of a
[composite view](workbench-and-lifecycle.md#composite-views): a toolbar over a
layout built by `src/app/view_layout.rs`, the builder composites share. A
popover belongs to its opening lifecycle and an extension-chosen ID per editor;
opening an ID again updates it in place and keeps the views of keyed members.
Popovers paint in opening order, newest on top, without avoiding one another.
State is in `crates/knot-model/src/editor/popovers.rs`, which holds each
anchor as an anchored range in the buffer, so edits move it. The content is
`PopoverContent` in `src/app/editor/popovers.rs`, which also places and paints
popovers; they are presentation state, never recorded, and close with their
editor or lifecycle.

The layout takes its natural height (`Sizing::Natural`): editor and text
members as tall as their lines up to `maxLines`, trees up to `maxRows`, rows as
their tallest member, columns as the sum, plus the toolbar. A width is `editor`
or `{ pixels }`, clamped to the text area. `pixels` are multiplied by the
[zoom](workbench-and-lifecycle.md#zoom) factor, where a composite's are window
pixels. `EditorView::popover_frames` places each below the anchor's last line,
else above its first, else on the side with more room, clamps the height to
that room so members scroll themselves, and omits a popover while its anchor is
out of view or folded away, so it follows scrolling.

A popover's views are children of its editor in the
[view tree](workbench-and-lifecycle.md#view-tree). Focus stays with the editor
unless the popover opened with `focus`, and moves back to the text when the
focused popover closes. Knot closes a popover for Escape, a click in the editor
or outside every popover, an edit of the buffer, or the deletion of its anchor,
and tells the owner through `onDidClosePopover`, coalesced like bar edits, with
the reason. An edit made while focus is inside a popover view does not close
them, since a popover may hold an editor on the same document; the model tells
edits apart by buffer revision. A toolbar click dispatches its command with the
anchoring editor captured. [Commands](commands.md#editor-popovers) covers keys.

### Editor zones

A zone shows the content of a popover (`PopoverContent`, the toolbar over a
layout with `Sizing::Natural`) in rows reserved between an editor's lines, so
it pushes the text apart instead of covering it. It sits above a line, or at the
line count below the last one, and belongs to its opening lifecycle and an
extension-chosen ID per editor; opening an ID again updates it in place. It is
presentation state, never recorded, and closes with its editor or lifecycle.

The wrap map holds each zone's opaque key, line, and row count, in whole rows,
so scrolling, folding, and edit-following stay integer-row; a zone's rows
belong to no line, and `position` reports them as the first row of the line
below, which the caret steps over. A line's rows are its zones, then its block
rows, then its text. `crates/knot-model/src/editor/zones.rs` owns the owner, ID,
and spec, and drives the wrap map through `EditorState`. The editor view
(`src/app/editor/zones.rs`) measures each zone's content while rendering,
rounds its height up to whole line heights, capped at the viewport's, and paints
it over the reserved rows at the text area's width, pinned when the text
scrolls sideways. A height change re-wraps and keeps the top row's text at the
top, except that the first rows of a zone above the top line show. A spec can
name a color key for a strip in the gutter's bar lane beside the zone's rows.

A zone's views are children of the editor in the
[view tree](workbench-and-lifecycle.md#view-tree), and it takes focus only when
opened with `focus`. A wheel over a zone scrolls the member under the pointer
when that can scroll, else the editor. An edit does not close a zone; it
follows its line, and one whose line is deleted moves to the start of the edit.
A click elsewhere does not close it either. While open, the editor and the
zone's views hold the key context `zone:<id>`, and Escape in a zone's view
goes to the keymap first and closes the zone, reported through
`onDidCloseZone`, only when no binding takes it.

## Syntax highlighting and languages

Highlight layers compose in a fixed order: syntax, then contribution
underlines; selection and decoration backgrounds paint beneath the text. Semantic tokens from a future
language client (D067) slot in above syntax. Syntax highlights are derived and
never stored as anchored ranges: each view queries its visible lines, with some
overscan, once per [syntax generation](core-and-buffers.md#syntax-state), and
painting, caret, hit testing, and IME geometry share that query, so bold and
italic captures keep geometry consistent. An injected layer paints over its
host, clipped to its included ranges.

Grammars are compiled in from the vendored sources of `knot-grammars` and named by stable native grammar IDs. Language
definitions are contributed data: extensions and personal config register an
LSP language ID, the grammar it parses with, the file names, extensions, and
shebang interpreters it claims, and its queries. Packages declare them in their
[manifest](extension-host.md#declarative-contributions), as the bundled
`@knot/language-*` packages do, or call the `languages` API. An
association claims patterns for an ID without defining the language, so
personal config redirects detection without replacing a package's language.

```text
contributes.languages
languages.register --> background query compilation --> LanguageRegistry
                                                            |
Open / Save As / restore / registration change --> detection
                                                            |
documents.setLanguage / Set Language Mode --> explicit ID   |
                                                            v
                                      BufferModel language --> SyntaxState
```

- `ApplicationLanguages` owns the registry and tracks every buffer with a
  language. Registrations and associations are lifecycle-owned and share one
  order: the latest registration defines an ID, and the latest registration or
  association claiming a file name, extension, or interpreter wins it, so
  removal reveals the previous one.
- A registration may carry `settings`, defaults for documents of its language
  that its lifecycle owns: unregistering or teardown removes them, and they
  are never user values. A document value beats them, then a user value for
  that language, then the defaults, then a global user value, so Make and Go
  keep tabs against a global spaces default. See
  [Setting defaults](../extension-api/languages-and-themes.md#setting-defaults).
- Queries compile on the background executor at registration, so a bad query
  is reported with its location and registrations compile in
  parallel; only the insertion runs on the foreground.
- Detection tries exact file names, then extensions, then the shebang
  interpreter. It runs when a document enters the collection and when
  persistence moves it to a new resource, never while typing, and never for a
  document whose language is explicit.
- A buffer keeps its ID even while nothing registers it and reports
  `plaintext` meanwhile, so personal config and restoration need no ordering
  against package startup. A registration change re-detects open documents and
  reattaches syntax wherever the resolved language changed; a language that
  injects reparses too, since its injections may resolve differently.
  Injections resolve by language ID, its lowercase, or a registered extension.
- Startup registers every package's languages before restoring windows, so
  restored documents paint highlighted from their first frame.
- A registration's editing data, its comment tokens and bracket pairs, is
  resolved with its defaults at registration and travels with its compiled
  syntax language, so native editing code reads it without calling
  JavaScript. Editing commands take the data of the deepest syntax layer at
  the selection start, so a code fence or an injected `<script>` uses its own
  language's comments with no lookup by ID. Markdown's inline language, the
  layer inside every paragraph, therefore registers Markdown's block comment
  too. A buffer without syntax has no editing data. The line and block
  comment toggles are plain functions over text and that configuration, with
  no buffer or view.
  Each bundled language package keeps line and block comment toggling cases
  in `test/cases/comments.jsonc`, which a product test runs through the native
  toggles on the registered configuration.
- Bracket matching reads the syntax tree with the registered pairs and no
  extra query. A bracket is a leaf token whose text is a pair's opener or
  closer, in the deepest layer holding it, and its partner is the first
  sibling in its direction with the paired text, skipping balanced pairs,
  so brackets inside strings and comments, which belong to larger leaves,
  never match, and a parse error leaves a bracket unmatched. Whether the
  caret is inside a string or comment, which `notIn` reads, comes from the
  `string` and `comment` highlight captures of the layer holding the text
  before it, dotted children included, so no grammar needs extra data. A
  string holds only offsets strictly inside it; a comment also holds its end
  unless its last line ends with the language's block comment closer.
  Markdown's inline language shares Markdown's bracket pairs, since it is the
  language at the caret inside paragraphs. Packages keep typing, Backspace,
  wrapping, jump, and highlight cases in `test/cases/brackets.jsonc`, run through
  an editor view; a language with bracket pairs must have cases.
- An optional `indents` query compiles with the others and drives native
  indentation. The evaluator follows nvim-treesitter's indent module over the
  tree of the deepest layer at a line's first non-blank byte, so a code fence
  indents as its language, and a layer without a query leaves its lines
  alone rather than falling back to its host's. It returns columns, or that
  a line keeps its indentation (inside an `@indent.ignore` node, such as a
  string) or moves with an earlier line (inside an `@indent.auto` node, such
  as a block comment). Within one reindent each line sees the indentation
  given to the lines above it. Inside a parse error, each opening bracket of
  the language's bracket pairs that the error leaves unclosed before the line
  indents it one level, at most once per row. Packages keep Enter, typing,
  and reindent cases in `test/cases/indents.jsonc`, which a product test runs
  through an editor view; a language with an indent query must have cases.
- An optional `folds` query lists the nodes whose lines can fold, as `@fold`
  captures, over every layer's tree. A multi-line node is a region from its
  first line through its last; a closing bracket that ends the node and
  starts the line stays visible, an indented block after a colon starts on
  the line of its header, and trailing blank lines are left out. A language
  without a query folds by indentation. The regions are candidates that
  Fold, Unfold, and Fold All choose among, cached per text revision and
  syntax generation on the buffer model; only collapsed folds are view
  state. Packages keep region cases in `test/cases/folds.jsonc`, which a
  product test runs through an editor view; a language with a folds query
  must have cases.
- An optional `symbols` query lists the document's named definitions in the
  tree-sitter tags convention (`@definition.<kind>` with a `@name`), over the
  root layer only; a symbol nests under the nearest symbol that contains it.
  The symbols are cached per text revision and syntax generation on the
  buffer model, like fold regions, and computed on the foreground. A symbols
  notification for an extension waits until the syntax tree is current with
  the text, and coalesces until its listener turn starts. Packages keep their
  cases in `test/cases/symbols.jsonc`, which a product test runs; a language
  with a symbols query must have cases.
- An optional `textobjects` query marks function, class, parameter, comment,
  and tag objects, as `@function`, `@class`, `@parameter`, `@comment`, and
  Knot's `@tag` captures, each with `.inner` and `.outer`, over every layer's
  tree, so a code fence or an injected `<script>` uses its own language.
  Nodes captured under one name span from the first to the last. A match
  without an inner capture has no inner range. For a range and an object, the
  model answers the chain of matches enclosing it, innermost first, and the
  starts and ends of the nearest matches around it; an empty range at a
  match's end is outside it. The matches are cached per text revision and
  syntax generation on the buffer model, like fold regions. The extension API
  reads them as `documents.textObjects` and `documents.textObjectNeighbors`,
  which wait for a current tree and report whether any layer defines the
  object, so Vim's `it`/`at` fall back to a text scan for a language without a
  query; counts and the nearest-match-on-the-line policy stay in the Vim
  package. Packages keep their cases in `test/cases/textobjects.jsonc`, which
  a product test runs; a language with a textobjects query must have cases.
- Expand Selection and Shrink Selection are native editor commands over the
  syntax tree. Expand grows the selection to the smallest named node, over
  all layers, that is strictly larger than it; Shrink pops back through the
  expansions. The stack holds only while the text revision and the selected
  range are what the last expand or shrink left, so any other selection
  change or edit clears it.
- The native Set Language Mode command offers the registered languages, or Auto
  Detect, in the window's transient picker. Extension buffers take a fixed
  language when created.
