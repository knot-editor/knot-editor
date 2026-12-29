// Tables of native definitions the fake answers from. Rust tests compare the
// grammars, capture names, and color keys with the native ones.
import type * as Knot from "knot";

/** The grammars compiled into Knot, as `languages.grammars()` lists them. */
export const GRAMMARS = [
  "bash", "c", "cpp", "css", "dockerfile", "dtd", "go", "html", "ini", "java", "javascript", "json", "just", "kotlin", "lua", "make",
  "markdown", "markdown_inline", "python", "ruby", "rust", "sql", "swift", "toml", "tsx", "typescript", "xml", "yaml",
];

/** The names a highlight capture resolves to, as `crates/knot-model/src/theme.rs` lists
 * them; queries should use these exactly so no capture is silently ignored. */
export const CAPTURE_NAMES: readonly string[] = [
  "attribute", "attribute.builtin", "boolean", "character", "character.special", "comment",
  "comment.documentation", "comment.error", "comment.note", "comment.todo", "comment.warning",
  "constant", "constant.builtin", "constant.macro", "constructor", "diff.delta", "diff.minus",
  "diff.plus", "function", "function.builtin", "function.call", "function.macro",
  "function.method", "function.method.call", "keyword", "keyword.conditional",
  "keyword.conditional.ternary", "keyword.coroutine", "keyword.debug", "keyword.directive",
  "keyword.directive.define", "keyword.exception", "keyword.function", "keyword.import",
  "keyword.modifier", "keyword.operator", "keyword.repeat", "keyword.return", "keyword.type",
  "label", "markup.heading", "markup.heading.1", "markup.heading.2", "markup.heading.3",
  "markup.heading.4", "markup.heading.5", "markup.heading.6", "markup.italic", "markup.link",
  "markup.link.label", "markup.link.url", "markup.list", "markup.list.checked",
  "markup.list.unchecked", "markup.math", "markup.quote", "markup.raw", "markup.raw.block",
  "markup.strikethrough", "markup.strong", "markup.underline", "module", "module.builtin",
  "number", "number.float", "operator", "property", "punctuation.bracket",
  "punctuation.delimiter", "punctuation.special", "string", "string.documentation",
  "string.escape", "string.regexp", "string.special", "string.special.path",
  "string.special.symbol", "string.special.url", "tag", "tag.attribute", "tag.builtin",
  "tag.delimiter", "type", "type.builtin", "type.definition", "variable", "variable.builtin",
  "variable.member", "variable.parameter", "variable.parameter.builtin",
];

/** The color keys native code defines, as the native table lists them. */
export const NATIVE_COLOR_KEYS: readonly string[] = [
  "background", "border", "border.hover", "breadcrumbs.active.foreground", "breadcrumbs.background", "breadcrumbs.foreground", "breadcrumbs.hover.background", "button.background", "button.hover.background",
  "button.primary.background", "button.primary.foreground", "button.primary.hover.background",
  "card.background", "card.focusedBorder", "diff.added", "diff.added.background",
  "diff.added.inline", "diff.modified", "diff.modified.background", "diff.removed", "diff.removed.background",
  "diff.removed.inline", "dropTarget.background", "editor.background", "editor.bar.background", "editor.bar.border", "editor.bracketMatch", "editor.cursor", "editor.findMatch", "editor.findMatchCurrent", "editor.findScope", "editor.foldPlaceholder", "editor.foreground", "editor.generated.detail", "editor.generated.heading",
  "editor.gutter.background", "editor.lineHighlight", "editor.lineNumber", "editor.lineNumber.active",
  "editor.markedText", "editor.ruler", "editor.selection", "editor.selectionHighlight", "editor.virtualText", "editor.virtualText.background", "editor.whitespace", "editor.whitespace.trailing", "editor.wordHighlight", "error", "graph.color0", "graph.color1", "graph.color2", "graph.color3", "graph.color4", "graph.color5", "graph.color6", "graph.color7", "gutter.annotation", "icon", "info", "input.background", "input.border", "input.focused.border", "keycap.background", "keycap.border", "keycap.foreground", "list.count.background", "list.group.foreground",
  "list.header.background", "list.hover.background", "list.match.foreground", "list.selected.background", "list.selected.foreground", "list.selected.inactive.background",
  "notification.background", "notification.border", "notification.description.foreground", "notification.error", "notification.foreground", "notification.info", "notification.warning",
  "popover.background", "popover.border",
  "project.color0", "project.color1", "project.color2", "project.color3", "project.color4", "project.color5", "project.color6", "project.color7", "project.color8", "project.color9", "scrim", "scrollbar.thumb",
  "statusBar.background", "statusBar.badge.foreground", "statusBar.border", "statusBar.foreground", "statusBar.item.hover.background", "stripe.selected.background", "stripe.separator", "stripe.shown.background", "success",
  "tab.accent", "tab.active.background", "tab.active.border", "tab.active.foreground", "tab.active.unfocused.background", "tab.active.unfocused.border", "tab.bar.background",
  "tab.inactive.background", "tab.inactive.foreground", "terminal.ansi.black",
  "terminal.ansi.blue", "terminal.ansi.brightBlack", "terminal.ansi.brightBlue",
  "terminal.ansi.brightCyan", "terminal.ansi.brightGreen", "terminal.ansi.brightMagenta",
  "terminal.ansi.brightRed", "terminal.ansi.brightWhite", "terminal.ansi.brightYellow",
  "terminal.ansi.cyan", "terminal.ansi.green", "terminal.ansi.magenta", "terminal.ansi.red",
  "terminal.ansi.white", "terminal.ansi.yellow", "terminal.background", "terminal.cursor",
  "terminal.foreground", "terminal.selection", "text", "text.accent", "text.muted", "toolbar.background", "warning", "window.background", "window.close.hover.foreground",
];

/** The native icon names; defining one is a DuplicateIcon. */
export const NATIVE_ICON_NAMES = ["file", "folder", "folder.open", "symbol", "tree.collapsed", "tree.expanded", "fold.reveal-above", "fold.reveal-below", "fallback"];

/** The settings native code defines, which a test can read without a package defining them. */
export const NATIVE_SETTINGS: readonly Knot.SettingDefinition[] = [
  { key: "font.size", type: "number", default: 14, description: "Text size in pixels" },
  { key: "editor.tabSize", type: "integer", default: 4, description: "Columns per tab stop in editor views" },
  { key: "editor.indentSize", type: "integerOrString", default: "tabSize", description: "Columns per indentation level, or \"tabSize\" to follow editor.tabSize" },
  { key: "editor.insertSpaces", type: "boolean", default: true, description: "Indent with spaces rather than tabs; a document whose text shows a clear style gets its own value" },
  { key: "editor.autoClosingBrackets", type: "boolean", default: true, description: "Insert the closer of a typed bracket or quote where the language allows, and step over or delete it with the opener" },
  { key: "editor.autoSurround", type: "boolean", default: true, description: "Wrap the selection when typing an opening bracket or quote over it" },
  { key: "editor.softWrap", type: "boolean", default: false, description: "Wrap long lines at the viewport width" },
  { key: "editor.lineNumbers", type: "string", default: "on", description: "Line numbers in the editor gutter" },
  { key: "editor.folding", type: "boolean", default: true, description: "Show the fold lane in the editor gutter" },
  { key: "editor.foldRevealLines", type: "integer", default: 20, description: "Lines that revealing above or below a hidden fold shows" },
  { key: "editor.showFoldingControls", type: "string", default: "mouseover", description: "When the fold lane shows chevrons on foldable lines" },
  { key: "theme.mode", type: "string", default: "dark", description: "Which theme applies" },
  { key: "theme.dark", type: "string", default: "Knot Islands Dark", description: "The theme used in dark mode" },
  { key: "theme.light", type: "string", default: "Knot Islands Light", description: "The theme used in light mode" },
  { key: "chrome.cardRadius", type: "number", default: -1, description: "Corner radius of the center and dock cards. From 0 to 24; -1 follows the theme" },
  { key: "chrome.cardGap", type: "number", default: -1, description: "Gap between cards, which is also their resize handle. From 0 to 24; -1 follows the theme" },
  { key: "chrome.cardInset", type: "number", default: -1, description: "Margin around the cards at the window edges. From 0 to 24; -1 follows the theme" },
  { key: "chrome.cardBorder", type: "number", default: -1, description: "Width of the card border, painted in the `border` color. From 0 to 4; -1 follows the theme" },
  { key: "chrome.tabBarHeight", type: "number", default: -1, description: "Height of tab bars and dock headers. From 20 to 48; -1 follows the theme" },
  { key: "chrome.stripeWidth", type: "number", default: -1, description: "Width of the tool stripes. From 24 to 64; -1 follows the theme" },
  { key: "chrome.accentWidth", type: "number", default: -1, description: "Thickness of the accent line under the active tab. From 0 to 6; -1 follows the theme" },
  { key: "chrome.tabRadius", type: "number", default: -1, description: "Corner radius of a tab, so the active tab can be a rounded pill. From 0 to 12; -1 follows the theme" },
  { key: "chrome.tabInset", type: "number", default: -1, description: "Space above and below the tabs inside the tab bar. From 0 to 12; -1 follows the theme" },
  { key: "chrome.toolbarTint", type: "number", default: -1, description: "How much of a window's accent color tints its toolbar, from 0 (none) to 1. From 0 to 1; -1 follows the theme" },
  { key: "icons.pack", type: "string", default: "", description: "The icon pack that restyles icons" },
  { key: "keymap.preset", type: "string", default: "knot", description: "The keymap preset that supplies default key bindings" },
  { key: "breadcrumbs.visible", type: "boolean", default: true, description: "Show the path of a file above its editor's text" },
  { key: "statusBar.visible", type: "boolean", default: true, description: "Show the status bar below the workbench" },
  { key: "statusBar.hiddenItems", type: "strings", default: [], description: "IDs of status bar items the bar skips" },
  { key: "notifications.popups", type: "boolean", default: true, description: "Show notices as popup cards" },
  { key: "notifications.position", type: "string", default: "bottomRight", description: "Where popups stack from" },
  { key: "notifications.timeout", type: "number", default: 8, description: "Seconds before a popup that dismisses itself hides" },
  { key: "messages.timeout", type: "number", default: 4, description: "Seconds before a message hides" },
  { key: "messages.placement", type: "string", default: "editor", description: "Where messages show" },
  { key: "notifications.maxVisible", type: "integer", default: 3, description: "How many popups show at once" },
  { key: "files.hidden", type: "strings", default: [".git", ".hg", ".svn", ".jj", "CVS", ".DS_Store", "Thumbs.db"], description: "Entries that file listings never show" },
  { key: "files.ignored", type: "strings", default: [], description: "Entries that listings mark ignored" },
  { key: "editor.detectIndentation", type: "boolean", default: true, description: "Detect a document's indentation from its text when it opens" },
  { key: "files.trimTrailingWhitespace", type: "string", default: "modified", description: "Which lines saving trims of trailing whitespace" },
  { key: "files.insertFinalNewline", type: "boolean", default: false, description: "Whether saving ends the file with a newline" },
  { key: "files.respectGitignore", type: "boolean", default: true, description: "Treat repository ignore file matches as ignored" },
  { key: "completion.styles", type: "strings", default: ["prefix", "flex"], description: "How pickers and completion lists match, in order: prefix, substring, flex, or orderless" },
];
