# Settings reference

Every setting Knot ships: native keys defined when the store is created, and
keys defined by bundled packages under `extensions/@knot/`. Native definitions
live in `crates/knot-model/src/settings.rs`, typed declarations in `crates/knot-host/src/js/knot/settings.d.ts`,
and package definitions in the owning package's `src/extension.ts`. This page
lists keys, types, and defaults; it does not repeat how settings work. See
[read and write settings](extension-api/settings.md#read-and-write-settings) for the
API, and `settings.rs` for the store.

## Scopes and precedence

Settings are one in-memory store shared by personal config and every package.
A value applies everywhere, or only where every fact of its scope matches:
`language` (a document's effective language ID), `view` (`editor`, `terminal`,
or a contributed view ID), `document` (a document's ID; such values end
when it closes), and `path` (a glob over normalized document paths, matched with
`globset`: the decoded path of the document's file, `/` separated, `*` within a
folder and `**` across folders; an untitled document has none, so path values
never apply to it). A read picks the matching value with the most facts, ties go
to the latest write, and with no match the default applies. Types are
`boolean`, `integer`, `number`, `string`, and `strings` (a list of strings).

The Scope column below says which facts the reader supplies. "Any" means the
reading view passes its language, view kind, document, and path, so any scope
applies. "Global" means the key is read without context, so only unscoped
values take effect.

## Project settings

A `.knot/settings.json` file in a folder sets values for every document below
that folder. Its top-level keys apply to the folder, and
`"languages": { "<id>": { … } }` scopes values to a language as well. The
bundled `@knot/project-settings` package writes each file's values with a
`path` scope of `<folder>/**`, plus `language` inside a language section.
Files nearer the document win. A path value and a document value have the same
number of facts, so whichever was written later wins: editing a file overrides
an earlier per-document toggle. Global keys never see path values. Invalid JSON
or a value of the wrong type raises a notice, and the file's other values still
apply. The file holds data only and runs no code.

A folder's `.editorconfig` applies the same way and is written before the
folder's `.knot/settings.json`, so Knot's own file wins. Its sections become
`path` globs: a section without `/` matches at any depth below the folder, one
with `/` is relative to it, and later sections win. These properties map:

| EditorConfig | Setting |
| --- | --- |
| `indent_style` | `editor.insertSpaces` |
| `indent_size` (`tab` is `"tabSize"`) | `editor.indentSize` |
| `tab_width` | `editor.tabSize` |
| `trim_trailing_whitespace` | `files.trimTrailingWhitespace` (`true` is `all`, `false` is `off`) |
| `insert_final_newline` | `files.insertFinalNewline` |

An indentation property also turns `editor.detectIndentation` off in its
scope. `end_of_line`, `charset`, `max_line_length`, `unset`, `root`, and
numeric ranges such as `{1..3}` are ignored, the last with a notice.

## Editor

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `editor.tabSize` | integer | `4` | Any (document scope used by the status bar picker); clamped to 1-32 | native | Columns per tab stop in editor views. |
| `editor.indentSize` | integer or string | `"tabSize"` | Any; clamped to 1-32 | native | Columns per indentation level; `"tabSize"` (or any other text) follows `editor.tabSize` in the same scope. With tabs, a level narrower than a tab stop indents with spaces. |
| `editor.insertSpaces` | boolean | `true` | Any; a document whose text shows a clear indentation style gets its own document-scoped value | native | Indent with spaces rather than tabs. |
| `editor.detectIndentation` | boolean | `true` | Any (resolved in the document's scope, language included) | native | Detect a document's indentation style and width from its text when it opens; the explicit command ignores it. |
| `editor.autoClosingBrackets` | boolean | `true` | Any | native | Insert the closer of a typed bracket or quote where the language allows, and step over or delete it with the opener. |
| `editor.autoSurround` | boolean | `true` | Any | native | Wrap the selection when typing an opening bracket or quote over it. |
| `editor.softWrap` | boolean | `false` | Any; Toggle Soft Wrap writes document scope; `language-markdown` sets `{ language: "markdown" }` | native | Wrap long lines at the viewport width. |
| `editor.rulers` | integers | `[]` | Any | native | Columns where editors draw a vertical guide behind the text. |
| `editor.scrollBeyondLastLine` | boolean | `true` | Any | native | Scroll until the last line is the first one visible; off stops with the last line at the bottom edge. |
| `editor.gutter` | boolean | `true` | Any | native | Show the gutter in editors that packages embed in their views; scope it to the view. Documents always show theirs. |
| `editor.lineNumbers` | string: `on`, `off`, `relative` | `"on"` | Any; other text means `on` | native | Line numbers in the editor gutter; `relative` numbers lines by distance from the cursor. |
| `editor.renderWhitespace` | string: `none`, `selection`, `trailing`, `all` | `"trailing"` | Any; other text means `none` | native | Marks spaces as dots and tabs as arrows: `selection` inside the selection, `trailing` also at line ends, `all` everywhere. |
| `editor.folding` | boolean | `true` | Any | native | Show the fold lane in the editor gutter. |
| `editor.foldRevealLines` | integer | `20` | Any; at least 1 | native | Lines that revealing above or below a hidden fold shows. |
| `editor.showFoldingControls` | string: `mouseover`, `always` | `"mouseover"` | Any; other text means `mouseover` | native | When the fold lane shows chevrons on foldable lines; collapsed folds always show one. |

## Files

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `files.trimTrailingWhitespace` | string: `off`, `modified`, `all` | `"modified"` | Any; other text means `modified` | native | Trim trailing spaces and tabs when saving, never on the cursor's line: `modified` trims the lines that differ from the version-control baseline (none without one), `all` every line. |
| `files.insertFinalNewline` | boolean | `true` | Any | native | End a non-empty file with a line terminator when saving. |
| `files.hidden` | strings | `[".git", ".hg", ".svn", ".jj", "CVS", ".DS_Store", "Thumbs.db"]` | Global | native | Gitignore-style patterns of entries `files.list` and `files.search` never return; a bare name matches at any depth. |
| `files.ignored` | strings | `[]` | Global | native | Gitignore-style patterns of entries `files.list` marks `ignored` and `files.search` skips, in addition to the repository ignore files. |
| `files.respectGitignore` | boolean | `true` | Global | native | Mark entries (and skip them in `files.search`) that `.gitignore`, `.ignore`, `.git/info/exclude`, and the global Git excludes file match as ignored. `.gitignore` files and the Git excludes apply only inside a Git repository. |
| `files.watchDocuments` | boolean | `true` | Global | native | Watch open documents for changes made outside Knot and recheck them when the application becomes active. A clean document whose file changed reloads in place, editing only the changed lines, and Undo restores the previous text. Turning it off releases the watches and stops rechecking; Save still reports a conflict. |
| `files.autoReload` | boolean | `true` | Global | native | Reload a clean document whose file changed outside Knot. When off, the document is marked changed on disk and asks Reload or Keep once focused, like a document with unsaved changes. |
| `files.autoSave.onFocusChange` | boolean | `true` | Any | native | Save a document when its editor loses Knot-side focus to another tab, pane, tool window, or editor. Overlays such as the palette and pickers do not count. |
| `files.autoSave.onWindowChange` | boolean | `true` | Any | native | Save every unsaved document when a Knot window stops being active. |
| `files.autoSave.afterDelay` | integer | `15000` | Any | native | Milliseconds without an edit after which a document saves itself; `0` disables it. Automatic saves skip the save cleanup, never prompt, and skip untitled, read-only, and changed-on-disk documents, and recovered documents until they are saved explicitly. |

## Appearance

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `font.size` | number | `14` | Any; scope `{ view: "terminal" }` to size terminals separately; clamped to 6-72 | native | Text size in pixels of editors and terminals. |
| `font.family` | string | `"Menlo"` on macOS, `"Consolas"` on Windows, `"DejaVu Sans Mono"` elsewhere | Any; scope `{ view: "terminal" }` or a language to vary it | native | Primary font family of editors, text inputs, and terminals. Text inputs read the unscoped value. |
| `font.fallbacks` | strings | Per platform: other common code fonts, then Arabic, CJK, and emoji fonts; see [typography](../crates/knot-model/src/typography.rs) | Same as `font.family` | native | Families tried for glyphs the primary family lacks. |
| `font.weight` | number | `400` | Same as `font.family`; clamped to 100-900 | native | Base weight; bold syntax styles and bold terminal cells stay at 700. |
| `font.lineHeight` | number | `1.2`, `1.0` for `{ view: "terminal" }` | Same as `font.family`; clamped to 0.8-3 | native | Row height of editors and terminals as a multiple of the font's ascent plus descent, rounded up to whole physical pixels. Terminals use 1.0 unless a value is set. Text inputs keep their own line height. |
| `font.ligatures` | boolean | `true` | Same as `font.family` | native | Form ligatures; `false` turns off the `calt` and `liga` OpenType features. |
| `font.features` | strings | `[]` | Same as `font.family` | native | OpenType features applied after `font.ligatures`: `"ss01"` turns one on, `"-calt"` off, `"cv05=2"` sets a value. Malformed entries are ignored. |
| `theme.mode` | string: `dark`, `light`, `system` | `"dark"` | Global; other text means `dark` | native | Which theme applies; `system` follows the system appearance. |
| `theme.dark` | string | `"Knot Islands Dark"` | Global | native | Theme name used in dark mode. |
| `theme.light` | string | `"Knot Islands Light"` | Global | native | Theme name used in light mode. |
| `chrome.cardRadius`, `chrome.cardGap`, `chrome.cardInset`, `chrome.cardBorder`, `chrome.tabBarHeight`, `chrome.stripeWidth`, `chrome.accentWidth`, `chrome.tabRadius`, `chrome.tabInset`, `chrome.toolbarTint` | number | `-1` | Global; clamped to each value's range, listed in `ThemeChrome` in `knot/appearance.d.ts` | native | Override the theme's value of the workbench chrome: the corner radius, gap, window margin, and border width of the cards, the tab bar height, the stripe width, the thickness of the active tab's accent line, the corner radius of a tab, the space above and below the tabs, and how strongly a window's accent color tints its toolbar. A negative value follows the theme. |


| `icons.pack` | string | `""` | Global | native | Name of the registered icon pack that restyles icons; empty means no pack. |

The `themes` package writes the three `theme.*` keys when the user picks a theme,
and `icons.pack` when the user runs Select Icon Pack.

## Terminal

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `terminal.mouseReportingEnabled` | boolean | `true` | Global | native | Report mouse input to the program in new terminals; Toggle Terminal Mouse Reporting still flips it per session. |
| `terminal.cursorStyle` | string: `block`, `bar`, `underline`, `hollow` | `"block"` | Global; other text means `block` | native | The cursor shape new terminals start with; a program's own shape still wins. |

## Workbench

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `keymap.preset` | string | `"knot"` | Global; an unregistered name selects `knot` | native | Keymap preset that supplies default key bindings. |
| `workbench.previewTabs` | boolean | `true` | Global | native | Open documents browsed from the explorer or search, and diffs, as preview tabs that the next preview replaces. |
| `workbench.restoreViewState` | boolean | `true` | Any (read in the document's scope) | native | Reopen a file with the selection, scroll position, and folds its last editor had. Off neither records nor applies; remembered states are kept. The most recent 1000 files are remembered, across all projects. |
| `workbench.bottomDockLayout` | string | `"contained"` | Global; an unknown value is `contained` | native | Where the bottom slots sit: `"contained"` under the center between the side slots, or `"full"` across the window width under them. |
| `workbench.toolStripes` | boolean | `true` | Global | native | Show a stripe of tool buttons on the left and right window edges. |
| `breadcrumbs.visible` | boolean | `true` | Global | native | Show the path of a file above its editor's text. |
| `breadcrumbs.icons` | boolean | `true` | Global | native | Show an icon before each breadcrumb segment. |
| `statusBar.visible` | boolean | `true` | Global | native | Show the status bar below the workbench. |
| `statusBar.hiddenItems` | strings | `[]` | Global | native | IDs of status bar items the bar skips; hidden items keep running. |
| `notifications.popups` | boolean | `true` | Global | native | Show notices as popup cards; with `false` they are only recorded. |
| `notifications.system` | boolean | `true` | Global | native | Send the notices that ask for it, such as a terminal's or a failed push, to the system's notification center while Knot is not the active app. |
| `notifications.position` | string | `"bottomRight"` | Global; an unknown value is `bottomRight` | native | Where popups stack from: `"bottomRight"`, `"bottomLeft"`, `"topRight"`, `"topLeft"`, or `"topCenter"`. |
| `notifications.timeout` | number | `8` | Global | native | Seconds before a popup that dismisses itself hides. |
| `notifications.maxVisible` | integer | `3` | Global | native | How many popups show at once; the rest collapse into a count. |
| `messages.placement` | string | `"editor"` | Global; an unknown value is `editor` | native | Where a window shows the message for a command's outcome: `"editor"`, `"statusBar"`, or `"off"` (never). |
| `messages.timeout` | number | `4` | Global | native | Seconds before a message hides. |

## Completion

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `completion.styles` | strings | `["prefix", "flex"]` | Global; unknown names are ignored, and a list with none selects the default | native | How pickers and completion lists match, in order of preference: `"prefix"`, `"substring"`, `"flex"` (fuzzy), or `"orderless"` (space-separated parts in any order). A candidate matches if any style matches it; earlier styles rank first, and items that match equally well keep their usual order, such as most recently used first. |
| `completion.auto` | boolean | `true` | Global | native | Open the editor's completion list while typing a word, after `completion.delay`; a provider's trigger character opens it at once. Show Completions opens it whatever this says. |
| `completion.delay` | integer | `30` | Global | native | Milliseconds of no typing before typing a word opens the completion list. |

## Pickers

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `picker.restoreQuery` | boolean | `true` | Global | native | Reopen a picker that opts in (file and search pickers) with the query it last held in the same workspace, selected so typing replaces it. Each picker, named by its title, remembers its own query, and the queries persist across restarts. A picker that opens with a query of its own keeps that one. |

## Extensions

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `extensions.disabled` | strings | `[]` | Global; read after pre-init and by Restart Extension, so set it in `pre-init.js`; unknown names are ignored | native | Names of packages, bundled or installed, that do not load. The startup report lists each as not loaded, and packages requiring one fail. |

## Bundled packages

| Key | Type | Default | Scope | Owner | Description |
| --- | --- | --- | --- | --- | --- |
| `vim.enabled` | boolean | `false` | Read with the editor's `document`, `language`, and `view: "editor"`, so scoped values turn Vim off for a language or view | `@knot/vim` | Edit with Vim's modes and keys. |
| `vim.regex` | string | `"vim"` | Read with the editor's `document`, `language`, and `view: "editor"` | `@knot/vim` | The syntax of search patterns and replacements: `"vim"` or `"rust"`, as Find's regex mode reads them. |
| `vim.ignoreCase` | boolean | `true` | Read with the editor's `document`, `language`, and `view: "editor"`; `:set ic` writes it for the document | `@knot/vim` | Ignore case when searching. |
| `vim.smartCase` | boolean | `true` | Read with the editor's `document`, `language`, and `view: "editor"`; `:set scs` writes it for the document | `@knot/vim` | Search case-sensitively when the pattern has an uppercase letter, even while ignoring case. |
| `diff.layout` | string: `sideBySide`, `inline` | `"sideBySide"` | Global; other text means `sideBySide` | `@knot/diff` | How a diff tab opens; Toggle Diff Layout changes one open tab. |
| `diff.collapseUnchanged` | boolean | `true` | Global | `@knot/diff` | Open a diff with each long run of unchanged lines hidden; Toggle Collapse Unchanged changes one open tab. |
| `diff.ignoreWhitespace` | boolean | `false` | Global | `@knot/diff` | Open a diff ignoring whitespace-only differences; the Ignore Whitespace button changes one open tab. |
| `diff.contextLines` | integer | `3` | Global; negative counts as 0 | `@knot/diff` | Unchanged lines kept beside each change when runs are hidden. |
| `wordHighlight.enabled` | boolean | `true` | Global | `@knot/word-highlight` | Highlight every whole-word occurrence of the word at the cursor. |
| `selectionHighlight.enabled` | boolean | `true` | Global | `@knot/word-highlight` | Highlight the other occurrences of the selected text. |
| `wordHighlight.delay` | integer | `250` | Global | `@knot/word-highlight` | Milliseconds the cursor rests before the highlights update. |
| `words.enabled` | boolean | `true` | Global | `@knot/words` | Offer the words of open documents as completions. |
| `words.auto` | boolean | `true` (`false` for `markdown`) | Language | `@knot/words` | Offer words while typing, except in plain text; Show Completions always does. |
| `words.minLength` | integer | `3` | Global | `@knot/words` | Characters of a word to type before typing offers words. |
| `words.scope` | string: `current`, `language`, `all` | `"language"` | Global | `@knot/words` | Which open documents word completion reads: the current one, the open ones of its language too, or every open one. |
| `explorer.autoReveal` | boolean | `true` | Global | `@knot/explorer` | Select the active file in the explorer whenever it changes. |
| `explorer.showIgnored` | boolean | `true` | Global | `@knot/explorer` | Show files and folders that ignore rules match, dimmed; off hides them. |
| `explorer.compactFolders` | boolean | `true` | Global | `@knot/explorer` | Show a chain of folders that each hold only one folder as one row, such as `src/main/java`. |
| `vcs.diff.base` | string: `head`, `index` | `"head"` | Global; other text means `head` | `@knot/vcs` | What a file's diff compares the working copy with: the last commit, with staged hunks dimmed, or the staged text. The Compare with Staged button changes one open tab. |
| `vcs.blame.currentLine` | boolean | `true` | Global | `@knot/vcs` | Show who last changed the line with the caret, and when, after the line. |
| `vcs.changes.compactFolders` | boolean | `true` | Global | `@knot/vcs` | In the tree layout of the Changes view and the log, show a chain of folders that each hold only one changed folder as one row, such as `src/main/java`. |
| `projects.rememberedLimit` | integer | `30` | Global | `@knot/projects` | How many unnamed projects to remember. The least recently opened are forgotten first; named and active projects, and projects holding unsaved text, are kept. |
| `projects.openInNewWindow` | boolean | `true` | Global | `@knot/projects` | Open projects and folders in a new window instead of replacing the current window. |

The other bundled packages (`find`, `search`, `search-everywhere`, `language-*`, `chrome`, `notifications`, `themes`) define no settings; some write native keys, as noted
above.
