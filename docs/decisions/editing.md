# Editing decisions

Native editing behavior over the buffer and its syntax tree. The
[decisions index](../decisions.md) lists every topic, and the
[documentation guide](../README.md#decisions) sets the entry rules.

## Language editing configuration

Comment tokens and bracket pairs describe a language as its grammar does, so
they are fields of the language registration rather than settings: they
replace with the language under the latest-registration rule, and a derived
language spreads `languages.get`, as a derived theme spreads `themes.get`.
Whether a feature is enabled stays a setting. Following Zed, one bracket list
with per-pair flags serves matching, auto-closing, and surrounding, rather than
VS Code's three parallel lists that must agree. A list of line comment tokens
lets uncommenting strip the longest, so a Rust doc comment never leaves `/ foo`.
Indentation comes from tree-sitter queries, as in Zed, Helix, and Neovim,
rather than regex patterns or bracket heuristics.

The bundled data departs from Zed where text-based matching would mislead: no
`<` pair in Rust or ECMAScript, where comparisons and arrows would mismatch, and
no `'` in Rust because of lifetimes. Quotes never auto-close in comments, so an
apostrophe stays single.

Packages keep behavior cases as JSONC beside their data, run by a generic Rust
product test through the native commands, so a package's data and the behavior
it produces are reviewed together. A package test against the in-memory host
could only restate the data, since the behavior is native. TypeScript case
modules were rejected: they add type checking but need Node, `build.rs`, or V8
to load them for Rust.

References: [languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages)
and [extension guide](../extension-api/languages-and-themes.md#register-a-language).

## Indentation

Use nvim-treesitter's indent captures and the semantics of its indent module,
evaluated natively, so upstream queries adapt with light edits and painting
never waits on JavaScript. Knot departs where the module mishandles ordinary
code: string contents and block-comment lines are content, not code to indent;
a block typed before its closer is an ERROR in every grammar, often swallowing
the enclosing block's closer too, and upstream queries otherwise rely on
auto-closing to avoid it; Python dedents one level after `return`, as VS Code
does, instead of upstream's column 0 below a nested block; and Rust arguments
indent one level, as rustfmt lays them out, since upstream's query has no
alignment.

Enter commits first and indents from the reparsed tree, as Zed and Neovim do,
because a typed `}` or `else` must already be in the tree and Python's scanner
needs a real newline; Helix's indenting from the tree before the edit cannot
see the typed text. Dropping the correction when another commit lands first
means a parse that overruns its foreground budget never races typing. Typing
only ever outdents, as in Zed and VS Code, and only when the match reaches the
caret, so a brace someone placed stays when they type ` else {` after it.
Reindenting pasted text is D135.

References: [languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages)
and [editor views](../architecture/editor-and-languages.md#editor-views).

## Brackets

Matching, auto-closing, and wrapping are native rather than an extension,
because the closer must land in the opener's commit and undo step, and an
extension command is an asynchronous turn that ordered key delivery keeps in
sequence but cannot join to the typed edit's commit. Neovim's autopair plugins
work only because its Lua runs synchronously in-process. The data stays
programmable through the registration, and settings turn the behavior off, as
VS Code and Zed split it.

Matching pairs the bracket tokens of one syntax node rather than scanning text,
so brackets inside strings and comments never match, and no per-language query
such as Zed's `brackets.scm` is needed. String and comment context reuses the
highlight query's captures rather than per-grammar node lists, since every
bundled query uses nvim-treesitter's names.

Behavior follows VS Code's defaults, the conventions most users know. Stepping
over a closer and deleting an empty pair apply only to closers the view
inserted, as VS Code's `auto` overtype does: overtyping any closer, as Sublime
Text and Helix do, inserts nothing when someone fixing unbalanced code needs an
extra `)`.

References: [editor views](../architecture/editor-and-languages.md#editor-views)
and [languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages).

## Editor gutter

The gutter is a fixed order of native lanes, and extensions fill two mark lanes
rather than defining lanes, because every lane would need its own width, order,
and input rules. Dots go in the marker lane and bars and deletion wedges in a
separate bar lane right of the numbers, where VS Code, IntelliJ, and Zed put
change bars. Bars in the shared marker lane were rejected: a change would hide
a diagnostic on the same line. Both lanes are always reserved, as VS Code's
glyph margin and Zed's gutter are, so text never shifts sideways when a mark
appears or clears. Showing one mark per line in each lane keeps a click
unambiguous: it runs the command of what is painted, and the tooltip shows the
message of the same mark. The message is a plain-text `hover` on the mark
rather than on the contribution, so view decorations carry it too; rich or
interactive hover content belongs to the provider-driven editor popovers.

A third lane, left of the line numbers, holds annotations such as blame. It
exists only while an editor has annotations, because its width depends on the
text. It is native and fixed in order like the others: extensions fill it per
editor and do not define lanes. Blame uses it rather than a decoration column
so the text can stay put at the top of the view while a run scrolls, and one
hover and click cover every row of the run. Blame ages are bucketed by the
date's position between the file's newest and oldest commit, as IntelliJ does,
so a young and an old file both use the whole color range.

The change colors are native `diff.added`, `diff.modified`, and `diff.removed`
keys rather than keys of the version control package, because comparing texts
is an editor feature shared by the change gutter and the diff package.

Relative line numbers exist because they cost one subtraction and a Vim mode
needs them. The cursor-line highlight has no setting because a theme can make
its color transparent.

Documents show the gutter and an editor member opts out with `gutter: false`,
because a setting cannot express that split: the store has one default per key.

References: [editor views](../architecture/editor-and-languages.md#editor-views)
and [extension guide](../extension-api/ui.md#read-only-generated-text).

## Editing commands

Editing commands follow VS Code's behavior and default bindings, because they
are the conventions most editor users already have in their fingers; macOS
keeps Cocoa's text keys, as every native text field does. Each command is one
model batch recording the selection before and after, so undo restores where
it started. Move Lines deletes and reinserts the neighbouring line rather than
replacing the span, so anchored contributions on the moved lines survive.
Those on the neighbouring line are lost, a bookmark there included, and that
is accepted: keeping them would take a native text move in the piece tree and
a move-aware `BufferChange` or range marks for extensions, too much core and
API surface for a minor loss. VS Code and Zed lose them too.

Indentation style and width are detected once, on load, and written as the
document-scoped `editor.insertSpaces` and `editor.tabSize` rather than fields
on the buffer, so a document's indentation is one resolved setting that the
status bar and any extension change with an ordinary write. A mixed file or an
unclear width falls back to the default rather than guessing. The width is
the most frequent step between consecutive indented lines, as in VS Code.
`editor.detectIndentation` turns the load-time detection off globally or per
language; the explicit command ignores it. `.editorconfig` files turn it off in their
scope (see [project settings](../settings.md#project-settings)).

`editor.indentSize` sets the columns per level apart from `editor.tabSize`,
the display width of a tab, so GNU-style code (levels of 4, tabs of 8) edits
correctly. Its default, `"tabSize"`, follows the tab size of the same scope,
as in VS Code, so a single width stays enough for most files. The setting
type is an integer or a string, read at use like `editor.renderWhitespace`,
rather than a dedicated enumeration type. With tabs, leading whitespace is a
tab per full tab stop and then spaces, as with Vim's `noexpandtab`: Tab,
indent, outdent, Enter, and reindent respell a line's leading whitespace from
its target column, and Backspace deletes trailing spaces back to the previous
level but never splits a tab.

Words split at VS Code's default separators rather than at Unicode word
boundaries alone: UAX #29 is designed for prose and keeps `some.thing`, `a:b`,
and `don't` as one word, which made double-click select both sides of a member
access. One definition serves double-click, word drags, and word movement.
Language-specific word characters, such as `-` in CSS, are D272.

References: [editor views](../architecture/editor-and-languages.md#editor-views)
and [languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages).

## Zoom, text size, and soft wrap

Zoom is one application level, as VS Code's window zoom is, rather than per view
or per window: someone zooming wants everything larger, chrome included, and one
level keeps every window consistent. It is a state-database record rather than a
setting, because settings are rebuilt from code on every launch while a level
chosen with a key must survive restarts. `font.size` is the per-scope setting,
so terminals can differ from editors while zoom scales both.

Wrapping measures monospace cells with `unicode-width` rather than shaping,
which would cost a shaping pass per line on every resize while cells cost a
scan; proportional fallback glyphs may make a row slightly off. Views rewrap
only changed lines from a per-revision log on the model, because the model's
pending change queue belongs to extension delivery and one view's consumption
would hide changes from the next. Toggle Soft Wrap writes a document-scoped
setting so every view of a document agrees and the choice ends with it.

An unwrapped line shows only its first 10,000 bytes, as VS Code stops
rendering at 10,000 characters, because shaping, painting, and positioning a
whole line grow with its length: a 5 MB minified line left Knot unresponsive.
Wrapping over-long lines regardless of the setting would keep all of the text
on screen, but overrides the user's choice; shaping only the horizontally
visible slice keeps one row but has to estimate where the slice starts from
cells, which drifts with wide characters, and touches every x computation.
Soft wrap shows the rest and stays fast, because rewrapping stays near the
edit and parsing near the rows on screen.

Movement that wrapping changes exists twice, as Emacs pairs `next-line` under
`line-move-visual` with `next-logical-line`: row movement by default, as VS Code
and Zed do, and logical twins, so a keymap such as a Vim mode chooses per key.

References: [editor views](../architecture/editor-and-languages.md#editor-views),
[zoom](../architecture/workbench-and-lifecycle.md#zoom), and
[core and buffers](../architecture/core-and-buffers.md#application-buffer-ownership).

## Typography

Fonts are `font.*` settings resolved per scope like `font.size`, so a terminal
or a language can differ without surface-specific keys.

`font.lineHeight` multiplies the font's own ascent plus descent rather than
its size, as VS Code's does. A multiple of the size clips tall fonts at a value
that suits short ones; a multiple of the font's height means 1 is the tightest
row that never clips, whatever the font, so one value can serve editors and
terminal grids alike.

Terminals shape runs of identically styled ASCII punctuation together and every
other cell alone. Shaping whole lines would let font advances drift from the
rounded cell grid that hit testing, the cursor, and wide characters rely on,
while punctuation runs are short enough that the drift stays under a pixel.
Letter ligatures, such as `www` or `0x`, were left out because joining letters
would make runs as long as words. Manual review in Fira Code and JetBrains Mono
showed `->`, `=>`, `!==`, and `|>` forming aligned to the grid.

References: [settings](../settings.md),
[editor views](../architecture/editor-and-languages.md#editor-views), and
[terminal sessions](../architecture/terminal.md).

## Folding

Fold state belongs to the view, as anchored byte ranges, so two views of one
document fold independently and edits keep a fold over its text. Hidden lines
are zero-row lines in the wrap map rather than a second line-to-row mapping, so
every row consumer counts visible rows with no parallel bookkeeping. Regions
come from a per-language query, with indentation as the fallback, so every
language folds usefully at once and a package refines it later. Revealing a
hidden position expands its folds, as VS Code does, rather than refusing the
move.

Rejected: fold state in the buffer, which would couple views and need an
ownership story across splits; and a fold-aware second row space, which every
row consumer would have to translate through.

Reference: [editor views](../architecture/editor-and-languages.md#editor-views).

## Syntax-tree text objects

Text objects come from per-language `textobjects` queries evaluated natively
over every layer's tree, named after nvim-treesitter-textobjects so its
queries adapt with little change. Extensions read matches for a fixed union of
objects, never tree-sitter nodes or generic captures, so the API stays stable
across grammar changes and no V8 object holds a tree. Vim keeps counts and
fallback policy in its package. Structural selection is native because the
selection is per-editor state.

Rejected: a generic node API (`nodeAt`, kinds, parents) or capture read, which
would expose grammar details to every package for five objects; and Vim
walking the tree itself, which would need that API and a round trip per key.

Reference: [syntax highlighting and languages](../architecture/editor-and-languages.md#syntax-highlighting-and-languages).
