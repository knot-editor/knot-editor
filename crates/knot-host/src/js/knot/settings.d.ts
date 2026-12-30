declare module "knot" {
  /**
   * The value type of every defined setting key. Native keys are declared
   * here; a package declares its own keys by merging into this interface:
   * `declare module "knot" { interface Settings { "lsp.timeout.launch": number } }`.
   */
  export interface Settings {
    /** Text size in pixels of editors and of terminals
     * when read in the { view: "terminal" } scope, so a terminal-scoped
     * value sizes terminals separately. Native default 14; views use at
     * least 6 and at most 72. */
    "font.size": number;
    /** Primary font family of editors, text inputs, and
     * terminals; scope it to { view: "terminal" } or a language to vary it.
     * Text inputs read the unscoped value. Native default is the platform's
     * code font, "Menlo" on macOS. */
    "font.family": string;
    /** Families tried for glyphs the primary family lacks. Native default
     * other common code fonts, then the platform's Arabic, CJK, and emoji
     * fonts. */
    "font.fallbacks": readonly string[];
    /** Base font weight; bold text stays at 700. Native default 400; views
     * use at least 100 and at most 900. */
    "font.weight": number;
    /** Row height of editors and terminals as a multiple of
     * the font's ascent plus descent, rounded up to whole physical pixels.
     * Native default 1.2; views use at least 0.8 and at most 3. */
    "font.lineHeight": number;
    /** Whether ligatures form; false turns off the calt and liga OpenType
     * features. Native default true. */
    "font.ligatures": boolean;
    /** OpenType features applied after font.ligatures: "ss01" turns one on,
     * "-calt" off, and "cv05=2" sets a value. Malformed entries are ignored.
     * Native default empty. */
    "font.features": readonly string[];
    /** Columns per tab stop in editor views. A document whose spaces show a
     * clear width when it opens follows that instead. Native default 4;
     * editors use at least 1 and at most 32. */
    "editor.tabSize": number;
    /** Columns per indentation level, or "tabSize" to follow `editor.tabSize`
     * in the same context. When indenting with tabs, leading whitespace is a
     * tab per full tab stop and then spaces, so a level narrower than a tab
     * stop indents with spaces. Native default "tabSize"; editors use at
     * least 1 and at most 32. */
    "editor.indentSize": number | "tabSize";
    /** Whether indenting inserts spaces rather than a tab. A document whose
     * own indentation is detected from its text when it opens follows that
     * instead. Native default true. */
    "editor.insertSpaces": boolean;
    /** Whether a document's indentation style and width are detected from its
     * text when it opens. The Detect Indentation from Content command ignores
     * it. Native default true. */
    "editor.detectIndentation": boolean;
    /** Whether typing an opening bracket or quote inserts its closer where
     * the language's bracket pairs allow, and typing that closer or Backspace
     * between the pair steps over or deletes it while the cursor stays
     * inside. Native default true. */
    "editor.autoClosingBrackets": boolean;
    /** Whether typing an opening bracket or quote over a selection wraps the
     * selection in the pair. Native default true. */
    "editor.autoSurround": boolean;
    /** Whether editor views wrap long lines at the viewport width. Toggle
     * Soft Wrap writes it scoped to one document, and the bundled Markdown
     * package sets it for { language: "markdown" }. Native default false. */
    "editor.softWrap": boolean;
    /** Columns where editors draw a vertical guide behind the text. */
    "editor.rulers": readonly number[];
    /** Whether an editor member of a package's view shows its gutter of line
     * numbers and markers, resolved in the scope of the view that holds it.
     * Documents always show theirs. Native default true. */
    "editor.gutter": boolean;
    /** Whether editor views scroll until the last row is the first visible
     * one, rather than stopping with it at the bottom edge. Native default
     * true. */
    "editor.scrollBeyondLastLine": boolean;
    /** Line numbers in the editor gutter: "on", "off", or "relative", which
     * numbers other lines by their distance from the cursor's line. Native
     * default "on"; other text means "on". */
    "editor.lineNumbers": "on" | "off" | "relative";
    /** Which spaces and tabs editors mark with dots and arrows: "none",
     * "selection", "trailing" (plus the selection), or "all". Native default
     * "none"; other text means "none". */
    "editor.renderWhitespace": "none" | "selection" | "trailing" | "all";
    /** Whether the gutter has a fold lane. Native default true. */
    "editor.folding": boolean;
    /** How many lines revealing above or below a hidden fold shows, at least
     * 1. Native default 20. */
    "editor.foldRevealLines": number;
    /** When the fold lane shows chevrons on foldable lines: "mouseover", while
     * the pointer is over the gutter, or "always". A collapsed fold always
     * shows one. Native default "mouseover"; other text means "mouseover". */
    "editor.showFoldingControls": "mouseover" | "always";
    /** Whether saving trims trailing spaces and tabs from every line except
     * the cursor's: "all" or "off". Native default "all". */
    "files.trimTrailingWhitespace": "modified" | "all" | "off";
    /** Whether saving ends a non-empty file with a line terminator. Native
     * default true. */
    "files.insertFinalNewline": boolean;
    /** Which theme applies: theme.dark's, theme.light's, or the one matching
     * the system appearance. Native default "dark"; other text means "dark". */
    "theme.mode": "dark" | "light" | "system";
    /** The theme name used in dark mode. Native default "Knot Islands Dark". */
    "theme.dark": string;
    /** The theme name used in light mode. Native default "Knot Islands Light". */
    "theme.light": string;
    /** Corner radius of the center and dock cards. From 0 to 24; native default -1 follows the theme. */
    "chrome.cardRadius": number;
    /** Gap between cards, which is also their resize handle. From 0 to 24; native default -1 follows the theme. */
    "chrome.cardGap": number;
    /** Margin around the cards at the window edges. From 0 to 24; native default -1 follows the theme. */
    "chrome.cardInset": number;
    /** Width of the card border, painted in the `border` color. From 0 to 4; native default -1 follows the theme. */
    "chrome.cardBorder": number;
    /** Height of tab bars and dock headers. From 20 to 48; native default -1 follows the theme. */
    "chrome.tabBarHeight": number;
    /** Width of the tool stripes. From 24 to 64; native default -1 follows the theme. */
    "chrome.stripeWidth": number;
    /** Font weight of a dock header's tab titles. From 100 to 900; native default -1 follows the theme. */
    /** Thickness of the accent line under the active tab. From 0 to 6; native default -1 follows the theme. */
    "chrome.accentWidth": number;
    /** Corner radius of a tab, so the active tab can be a rounded pill. From 0 to 12; native default -1 follows the theme. */
    "chrome.tabRadius": number;
    /** Space above and below the tabs inside the tab bar. From 0 to 12; native default -1 follows the theme. */
    "chrome.tabInset": number;
    /** How much of a window's accent color tints its toolbar, from 0 (none) to 1. Native default -1 follows the theme. */
    "chrome.toolbarTint": number;
    /** The icon pack that restyles icons; empty uses the default icons.
     * Native default "". */
    "icons.pack": string;
    /** The keymap preset that supplies default bindings. Native default
     * "knot"; an unregistered name selects "knot". */
    "keymap.preset": string;
    /** Whether documents browsed from the explorer or search, and views opened
     * with `preview`, open as preview tabs that the next preview replaces.
     * Native default true. */
    "workbench.previewTabs": boolean;
    /** Whether a reopened file gets back the selection, scroll position, and
     * folds its last editor had. Native default true. */
    "workbench.restoreViewState": boolean;
    /** Where the bottom side sits: "contained" under the center between the
     * left and right sides, or "full" across the window width under them.
     * Native default "contained". */
    "workbench.bottomDockLayout": "contained" | "full";
    /** Whether the left and right window edges show stripes of tool
     * buttons. Native default true. */
    "workbench.toolStripes": boolean;
    /** Whether editors of files show their path as a breadcrumb strip above
     * the text. Native default true. */
    "breadcrumbs.visible": boolean;
    /** Whether breadcrumb segments show an icon before their label. Native
     * default true. */
    "breadcrumbs.icons": boolean;
    /** Whether windows show the status bar. Native default true. */
    "statusBar.visible": boolean;
    /** IDs of status items the bar skips. Hidden items keep running, so a
     * package that registered one is unaffected. Native default empty. */
    "statusBar.hiddenItems": readonly string[];
    /** Whether notices pop up as cards in the window; with false they are
     * only recorded. Native default true. */
    "notifications.popups": boolean;
    /** Whether notices that ask for it reach the system's notification center while
     * Knot is not the active app. Native default true. */
    "notifications.system": boolean;
    /** Where popups stack from. Native default "bottomRight". */
    "notifications.position": "bottomRight" | "bottomLeft" | "topRight" | "topLeft" | "topCenter";
    /** Seconds before a popup that dismisses itself hides. Native default 8. */
    "notifications.timeout": number;
    /** How many popups show at once; the rest collapse into a count. Native
     * default 3. */
    "notifications.maxVisible": number;
    /** Seconds before a message about a command's outcome hides. Native
     * default 4. */
    "messages.timeout": number;
    /** Where messages show. Native default "statusBar". */
    "messages.placement": "statusBar" | "editor" | "off";
    /** Whether new terminals report mouse input to the running program.
     * Native default true. */
    "terminal.mouseReportingEnabled": boolean;
    /** The cursor shape new terminals start with. Native default "block";
     * a program's own shape still wins. */
    "terminal.cursorStyle": "block" | "bar" | "underline" | "hollow";
    /** Gitignore-style patterns of entries that `files.list` never returns.
     * Native default `.git`, `.hg`, `.svn`, `.jj`, `CVS`,
     * `.DS_Store`, and `Thumbs.db`. */
    "files.hidden": readonly string[];
    /** Gitignore-style patterns of entries that `files.list` marks `ignored`,
     * in addition to the repository ignore files. Native default empty. */
    "files.ignored": readonly string[];
    /** Whether `.gitignore`, `.ignore`, `.git/info/exclude`, and the global
     * Git excludes file mark entries ignored. Native default true. */
    "files.respectGitignore": boolean;
    /** Whether Knot watches open documents for changes made outside it, and
     * rechecks them when the application becomes active. Native default true. */
    "files.watchDocuments": boolean;
    /** Whether a clean document whose file changed outside Knot reloads at
     * once. When false it is marked and, once focused, asks Reload or Keep
     * like a document with unsaved changes. Native default true. */
    "files.autoReload": boolean;
    /** Whether a document saves itself when its editor loses Knot-side focus
     * to another tab, pane, tool window, or editor. Automatic saves skip the
     * save cleanup and never prompt. Native default true. */
    "files.autoSave.onFocusChange": boolean;
    /** Whether every unsaved document saves itself when a Knot window stops
     * being active. Native default true. */
    "files.autoSave.onWindowChange": boolean;
    /** Milliseconds without an edit after which a document saves itself; 0
     * disables it. Native default 15000. */
    "files.autoSave.afterDelay": number;
    /** Whether typing opens the editor's completion list by itself; Show
     * Completions and a provider's trigger characters still open it. Native
     * default true. */
    "completion.auto": boolean;
    /** Milliseconds of no typing before typing a word opens the completion
     * list. Native default 30. */
    "completion.delay": number;
    /** Whether a picker reopens with the query it last held in the workspace,
     * selected so typing replaces it. Native default true. */
    "picker.restoreQuery": boolean;
    /** How pickers and completion lists match, in order of preference:
     * "prefix", "substring", "flex" (fuzzy), or "orderless" (space-separated
     * parts in any order). A candidate matches if any style matches it, and
     * earlier styles rank first. Unknown names are ignored. Native default
     * ["prefix", "flex"]. */
    "completion.styles": readonly string[];
    /** Names of packages, bundled or installed, that do not load. Startup
     * reads it after pre-init, and Restart Extension reads it again, so set it
     * in `pre-init.js`. Unknown names are ignored. Native default []. */
    "extensions.disabled": readonly string[];
  }
  export type SettingKey = keyof Settings & string;
  /** "integer" accepts safe integers; "number" accepts any finite number;
   * "strings" accepts an array of strings and "integers" an array of integers;
   * "integerOrString" accepts a safe integer or a string. */
  export type SettingType =
    | "boolean"
    | "integer"
    | "number"
    | "string"
    | "strings"
    | "integers"
    | "integerOrString";
  export interface SettingDefinition<K extends SettingKey = SettingKey> {
    /** Flat dotted name saying what the key sets, such as "lsp.timeout.launch". */
    readonly key: K;
    readonly type: SettingType;
    /** Applies when no value matches a context; must be of `type`. */
    readonly default: Settings[K];
    /** Shown by a future settings UI. */
    readonly description: string;
  }
  /**
   * Facts that must all match where a value applies, or that describe the
   * context of a read. `language` is a document's effective language ID;
   * `view` is a native surface kind ("editor", "terminal", "bar") or a contributed
   * view ID, as for keybindings; `document` is a document's ID, whose values
   * the application drops when the document closes; `path` is a glob over
   * document paths, `/` separated (`*` stays within a folder, `**` crosses
   * folders), and a read passes the document's path.
   */
  export interface SettingsScope {
    readonly language?: string | null;
    readonly view?: string | null;
    readonly document?: DocumentId | null;
    readonly path?: string | null;
  }
  /**
   * One application-wide store of settings shared by personal config and every
   * package. A write replaces the value for exactly its key and scope, and a
   * later write replaces an earlier one whoever made it, so personal overrides
   * belong in post-init. Values live in memory only: config and packages write
   * them again on every launch, and teardown and Restart Extension remove none.
   *
   * A read resolves the matching value with the most scope facts, ties going
   * to the latest write; with none, the definition's default applies. A value
   * may be written before its key is defined: define validates it, drops a
   * value of the wrong type with a note in the extension report, and keys never
   * defined stay inert. Writes resolve after the store commits.
   * @throws TypeError for invalid keys, values, scopes or definitions.
   */
  export const settings: Readonly<{
    /** Define a lifecycle-owned key. Teardown removes the definition and keeps
     * its values, so a restarted package defines it again.
     * @throws HostError with DuplicateSetting when native code or a live
     * lifecycle defined the key, or Cancelled. */
    define<K extends SettingKey>(definition: SettingDefinition<K>): Promise<void>;
    /** Write one value, or several at once; a value of the wrong type for a
     * defined key rejects the whole call and writes nothing.
     * @throws HostError with SettingTypeMismatch (details: key, expected) or
     * Cancelled. */
    set<K extends SettingKey>(key: K, value: Settings[K], scope?: SettingsScope): Promise<void>;
    set(values: Partial<Settings>, scope?: SettingsScope): Promise<void>;
    /** The value for a context, or the default when none matches; undefined
     * for a key that is not defined. */
    get<K extends SettingKey>(key: K, facts?: SettingsScope): Promise<Settings[K] | undefined>;
    /** Remove the value for exactly this key and scope, revealing the next
     * match. Resetting a missing value succeeds. */
    reset(key: SettingKey, scope?: SettingsScope): Promise<void>;
    /** Call `listener` with the key after every write or reset of it, in any
     * scope, including this caller's own. Call get for the contexts that
     * matter. Notifications reach one listener in order, and it stops with
     * its lifecycle. */
    observe(key: SettingKey, listener: (key: SettingKey) => void | Promise<void>): Promise<Disposable>;
  }>;
}
