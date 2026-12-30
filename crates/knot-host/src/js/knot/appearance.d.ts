declare module "knot" {
  /** Which defaults fill the colors a theme leaves out. */
  export type ThemeAppearance = "dark" | "light";
  /**
   * The name of a theme color, native or defined with
   * `themes.defineColor`, such as "error", "text.muted", or "diff.add". A key
   * nobody defines paints as interface text, so a contribution may name a key
   * whose definition arrives later.
   */
  export type ColorKey = string;
  /**
   * Colors by key, each "#rrggbb" or "#rrggbbaa". Native keys are declared
   * here; a package declares the keys it defines by merging into this
   * interface. A theme may set any key: one nobody defines is kept and stays
   * inert until something defines it.
   */
  export interface ThemeColors {
    readonly [key: string]: string | undefined;
    /** Window and pane background. */
    readonly "background"?: string;
    /** Dividers and panel borders. */
    readonly "border"?: string;
    /** A resizable divider under the pointer. */
    readonly "border.hover"?: string;
    /** The file segment of the breadcrumb strip. */
    readonly "breadcrumbs.active.foreground"?: string;
    /** The strip of path segments above an editor's text. */
    readonly "breadcrumbs.background"?: string;
    /** Folder segments and separators of the breadcrumb strip. */
    readonly "breadcrumbs.foreground"?: string;
    /** The breadcrumb segment under the pointer. */
    readonly "breadcrumbs.hover.background"?: string;
    /** Inline action buttons. */
    readonly "button.background"?: string;
    /** An inline action button under the pointer. */
    readonly "button.hover.background"?: string;
    /** The main action button, and checked checkboxes. */
    readonly "button.primary.background"?: string;
    /** The label of the main action button. */
    readonly "button.primary.foreground"?: string;
    /** The main action button under the pointer. */
    readonly "button.primary.hover.background"?: string;
    /** The cards of the center and the docks. */
    readonly "card.background"?: string;
    /** The outline of the focused pane. */
    readonly "card.focusedBorder"?: string;
    /** Lines a text added, in the gutter and in diffs. */
    readonly "diff.added"?: string;
    /** Lines a diff view's other side lacks, behind the text. */
    readonly "diff.added.background"?: string;
    /** Words a diff view's modified side changed within a line, over the line band. */
    readonly "diff.added.inline"?: string;
    /** Lines a text changed, in the gutter and in diffs. */
    readonly "diff.modified"?: string;
    /** Lines a diff view's sides differ in, behind the text. */
    readonly "diff.modified.background"?: string;
    /** Lines a text removed, in the gutter and in diffs. */
    readonly "diff.removed"?: string;
    /** Lines only a diff view's original side has, behind the text. */
    readonly "diff.removed.background"?: string;
    /** Words a diff view's original side changed within a line, over the line band. */
    readonly "diff.removed.inline"?: string;
    /** Where a dragged tab would land. */
    readonly "dropTarget.background"?: string;
    /** Text editor background. */
    readonly "editor.background"?: string;
    /** Bars extensions open above an editor's text, such as Find. */
    readonly "editor.bar.background"?: string;
    /** The line below each editor bar. */
    readonly "editor.bar.border"?: string;
    /** Background of the bracket at the cursor and its partner. */
    readonly "editor.bracketMatch"?: string;
    /** Text cursor. */
    readonly "editor.cursor"?: string;
    /** Background of each text match of an open Find bar. */
    readonly "editor.findMatch"?: string;
    /** Background of the match Find has selected. */
    readonly "editor.findMatchCurrent"?: string;
    /** Background of the range Find in Selection limits its search to. */
    readonly "editor.findScope"?: string;
    /** The placeholder after the first line of a collapsed fold. */
    readonly "editor.foldPlaceholder"?: string;
    /** Unhighlighted editor text. */
    readonly "editor.foreground"?: string;
    /** Line and column numbers and headers in generated text such as search results. */
    readonly "editor.generated.detail"?: string;
    /** Bold names, such as files or marks, in generated text such as search results. */
    readonly "editor.generated.heading"?: string;
    /** The editor gutter beside the text. */
    readonly "editor.gutter.background"?: string;
    /** Background of the cursor's line while nothing is selected. */
    readonly "editor.lineHighlight"?: string;
    /** Line numbers. */
    readonly "editor.lineNumber"?: string;
    /** The cursor line's number. */
    readonly "editor.lineNumber.active"?: string;
    /** Underline of text being composed by an input method. */
    readonly "editor.markedText"?: string;
    /** Vertical guides at the columns of an editor's rulers. */
    readonly "editor.ruler"?: string;
    /** Selected text. */
    readonly "editor.selection"?: string;
    /** Background of the other occurrences of the selected text. */
    readonly "editor.selectionHighlight"?: string;
    /** Text extensions draw in an editor that is not in the buffer, such as diagnostic messages. */
    readonly "editor.virtualText"?: string;
    /** Behind inline text extensions draw among a line's characters, such as inlay hints. */
    readonly "editor.virtualText.background"?: string;
    /** The dots and arrows that mark spaces and tabs. */
    readonly "editor.whitespace"?: string;
    /** The markers of trailing spaces and tabs, and, faintly, their background. */
    readonly "editor.whitespace.trailing"?: string;
    /** Background of the occurrences of the word at the cursor. */
    readonly "editor.wordHighlight"?: string;
    /** Errors and failures. */
    readonly "error"?: string;
    /** Graph color 0, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color0"?: string;
    /** Graph color 1, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color1"?: string;
    /** Graph color 2, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color2"?: string;
    /** Graph color 3, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color3"?: string;
    /** Graph color 4, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color4"?: string;
    /** Graph color 5, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color5"?: string;
    /** Graph color 6, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color6"?: string;
    /** Graph color 7, for the lines and dots of a tree's graph such as branches. A theme may choose any hue. */
    readonly "graph.color7"?: string;
    /** The text of the gutter's annotation lane, such as blame. */
    readonly "gutter.annotation"?: string;
    /** Icons that choose no color. */
    readonly "icon"?: string;
    /** Informational markers. */
    readonly "info"?: string;
    /** Text fields in editor bars. */
    readonly "input.background"?: string;
    /** Border of a text field. */
    readonly "input.border"?: string;
    /** Border of the text field with focus. */
    readonly "input.focused.border"?: string;
    /** The chip around each key of a key binding. */
    readonly "keycap.background"?: string;
    /** Border of a key chip. */
    readonly "keycap.border"?: string;
    /** The key in a key chip. */
    readonly "keycap.foreground"?: string;
    /** The pill behind a tree section title's count. */
    readonly "list.count.background"?: string;
    /** Group titles in trees. */
    readonly "list.group.foreground"?: string;
    /** The band behind a header row of a tree. */
    readonly "list.header.background"?: string;
    /** A list or tree row under the pointer. */
    readonly "list.hover.background"?: string;
    /** Characters a filter query matched in a list row. */
    readonly "list.match.foreground"?: string;
    /** The selected list or tree row. */
    readonly "list.selected.background"?: string;
    /** Text of the selected list or tree row. */
    readonly "list.selected.foreground"?: string;
    /** The selected row of a tree without focus. */
    readonly "list.selected.inactive.background"?: string;
    /** Notification popup cards. */
    readonly "notification.background"?: string;
    /** Border of notification popup cards. */
    readonly "notification.border"?: string;
    /** The message of a notification popup. */
    readonly "notification.description.foreground"?: string;
    /** The icon of an error notification. */
    readonly "notification.error"?: string;
    /** The title of a notification popup. */
    readonly "notification.foreground"?: string;
    /** The icon of an informational notification. */
    readonly "notification.info"?: string;
    /** The icon of a warning notification. */
    readonly "notification.warning"?: string;
    /** Pickers, the command palette, completion, and reports. */
    readonly "popover.background"?: string;
    /** Border of popovers. */
    readonly "popover.border"?: string;
    /** Project color 0, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color0"?: string;
    /** Project color 1, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color1"?: string;
    /** Project color 2, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color2"?: string;
    /** Project color 3, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color3"?: string;
    /** Project color 4, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color4"?: string;
    /** Project color 5, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color5"?: string;
    /** Project color 6, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color6"?: string;
    /** Project color 7, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color7"?: string;
    /** Project color 8, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color8"?: string;
    /** Project color 9, behind the initials of a project badge. A theme may choose any hue. */
    readonly "project.color9"?: string;
    /** Dims the window behind a modal surface. */
    readonly "scrim"?: string;
    /** Scrollbar thumb. */
    readonly "scrollbar.thumb"?: string;
    /** The status bar below the workbench. */
    readonly "statusBar.background"?: string;
    /** The text of a status bar badge, on its own color. */
    readonly "statusBar.badge.foreground"?: string;
    /** The line above the status bar. */
    readonly "statusBar.border"?: string;
    /** Status bar items that choose no color. */
    readonly "statusBar.foreground"?: string;
    /** A status bar item that runs a command, under the pointer. */
    readonly "statusBar.item.hover.background"?: string;
    /** The button of the focused tool window in a stripe. */
    readonly "stripe.selected.background"?: string;
    /** The line between groups of tool buttons in a stripe. */
    readonly "stripe.separator"?: string;
    /** The button of a tool window that shows without focus. */
    readonly "stripe.shown.background"?: string;
    /** Success markers. */
    readonly "success"?: string;
    /** The line under the active tab. */
    readonly "tab.accent"?: string;
    /** The active tab. */
    readonly "tab.active.background"?: string;
    readonly "tab.active.border"?: string;
    /** Title of the active tab. */
    readonly "tab.active.foreground"?: string;
    readonly "tab.active.unfocused.background"?: string;
    readonly "tab.active.unfocused.border"?: string;
    /** The tab bar behind the tabs. */
    readonly "tab.bar.background"?: string;
    /** Inactive tabs. */
    readonly "tab.inactive.background"?: string;
    /** Titles of inactive tabs. */
    readonly "tab.inactive.foreground"?: string;
    /** ANSI black. */
    readonly "terminal.ansi.black"?: string;
    /** ANSI blue. */
    readonly "terminal.ansi.blue"?: string;
    /** ANSI bright black. */
    readonly "terminal.ansi.brightBlack"?: string;
    /** ANSI bright blue. */
    readonly "terminal.ansi.brightBlue"?: string;
    /** ANSI bright cyan. */
    readonly "terminal.ansi.brightCyan"?: string;
    /** ANSI bright green. */
    readonly "terminal.ansi.brightGreen"?: string;
    /** ANSI bright magenta. */
    readonly "terminal.ansi.brightMagenta"?: string;
    /** ANSI bright red. */
    readonly "terminal.ansi.brightRed"?: string;
    /** ANSI bright white. */
    readonly "terminal.ansi.brightWhite"?: string;
    /** ANSI bright yellow. */
    readonly "terminal.ansi.brightYellow"?: string;
    /** ANSI cyan. */
    readonly "terminal.ansi.cyan"?: string;
    /** ANSI green. */
    readonly "terminal.ansi.green"?: string;
    /** ANSI magenta. */
    readonly "terminal.ansi.magenta"?: string;
    /** ANSI red. */
    readonly "terminal.ansi.red"?: string;
    /** ANSI white. */
    readonly "terminal.ansi.white"?: string;
    /** ANSI yellow. */
    readonly "terminal.ansi.yellow"?: string;
    /** Terminal background and default cell background. */
    readonly "terminal.background"?: string;
    /** Terminal cursor. */
    readonly "terminal.cursor"?: string;
    /** Default terminal text. */
    readonly "terminal.foreground"?: string;
    /** Selected terminal cells. */
    readonly "terminal.selection"?: string;
    /** Default interface text. */
    readonly "text"?: string;
    /** Interface text that acts, such as buttons and links. */
    readonly "text.accent"?: string;
    /** Secondary interface text. */
    readonly "text.muted"?: string;
    /** The main toolbar above the workbench. */
    readonly "toolbar.background"?: string;
    /** Warnings. */
    readonly "warning"?: string;
    /** The window behind the cards, the toolbar, and the status bar. */
    readonly "window.background"?: string;
    /** The glyph of the window's close button under the pointer, on the error color. */
    readonly "window.close.hover.foreground"?: string;
  }
  export interface ThemeSyntaxStyle {
    /** "#rrggbb" or "#rrggbbaa". */
    readonly color?: string;
    readonly fontStyle?: "normal" | "italic";
    /** From 100 to 900; 700 is bold. */
    readonly fontWeight?: number;
    readonly underline?: boolean;
    readonly strikethrough?: boolean;
  }
  /**
   * The shape and weight of the workbench chrome, in pixels at 100% zoom
   * except the weight. A value a theme leaves out keeps its Islands default,
   * and a `chrome.*` setting overrides the theme's value.
   */
  export interface ThemeChrome {
    /** Corner radius of the center and dock cards, 0 to 24. */
    readonly cardRadius?: number;
    /** Gap between cards, which is also their resize handle, 0 to 24. */
    readonly cardGap?: number;
    /** Margin around the cards at the window edges, 0 to 24. */
    readonly cardInset?: number;
    /** Width of the card border in the `border` color, 0 to 4. */
    readonly cardBorder?: number;
    /** Height of tab bars and dock headers, 20 to 48. */
    readonly tabBarHeight?: number;
    /** Width of the tool stripes, 24 to 64. */
    readonly stripeWidth?: number;
    /** Thickness of the accent line under the active tab, 0 to 6. */
    readonly accentWidth?: number;
    /** Corner radius of a tab, so the active tab can be a rounded pill, 0 to 12. */
    readonly tabRadius?: number;
    /** Space above and below the tabs inside the tab bar, 0 to 12. */
    readonly tabInset?: number;
    /** How much of a window's accent color tints its toolbar, 0 to 1. */
    readonly toolbarTint?: number;
  }
  export interface ThemeDefinition {
    readonly name: string;
    readonly appearance: ThemeAppearance;
    readonly colors?: ThemeColors;
    readonly chrome?: ThemeChrome;
    /** Styles by capture name (nvim-treesitter's) or a dotted prefix of
     * one, such as "markup"; a capture takes its longest styled prefix. */
    readonly syntax?: Readonly<Record<string, ThemeSyntaxStyle>>;
  }
  export interface ThemeInfo {
    readonly name: string;
    readonly appearance: ThemeAppearance;
  }
  export interface ColorDefinition {
    /** Flat dotted name, such as "diff.add". */
    readonly key: string;
    /** Shown by a future settings UI. */
    readonly description: string;
    /** For each appearance, "#rrggbb", "#rrggbbaa", or another key whose
     * color to use. */
    readonly defaults: Readonly<{ dark: string; light: string }>;
  }
  /**
   * Themes and color keys. The latest registration of a name defines that
   * theme, and disposal or teardown reveals the previous one. The theme.mode,
   * theme.dark, and theme.light settings select the theme; it is resolved
   * when startup completes and again whenever the selection or, in "system"
   * mode, the system appearance changes, so register themes in activation.
   * A color the theme leaves out takes its key's default for the theme's
   * appearance; an unregistered selection uses the defaults alone.
   */
  export const themes: Readonly<{
    /** Register a lifecycle-owned theme.
     * @throws TypeError for invalid fields or colors; HostError with
     * UnknownCapture (details: capture) or Cancelled. */
    register(definition: ThemeDefinition): Promise<Disposable>;
    /** The registration of `name` that applies, with every field present. */
    get(name: string): Promise<ThemeDefinition | null>;
    /** Every registered theme, sorted by name. */
    list(): Promise<readonly ThemeInfo[]>;
    /** Define a lifecycle-owned color key; teardown removes it.
     * @throws TypeError for invalid fields; HostError with DuplicateColor
     * when native code or a live lifecycle defined the key, or Cancelled. */
    defineColor(definition: ColorDefinition): Promise<void>;
  }>;
  /**
   * What an icon draws: a builtin Lucide glyph by its kebab-case name
   * (`{ lucide: "folder-open" }`) or an SVG document (`{ svg }`). `color`
   * is a color key, which paints the icon in that single color, or
   * "original", which keeps an SVG's own colors; without it the surface's
   * icon color applies.
   */
  export type IconDefinition =
    | { readonly lucide: string; readonly color?: ColorKey }
    | { readonly svg: string; readonly color?: ColorKey | "original" };
  export interface IconPack {
    /** The value of the `icons.pack` setting that selects this pack. */
    readonly name: string;
    /** Icon definitions by name; a name the pack leaves out falls back to
     * the default level. */
    readonly icons: Readonly<Record<string, IconDefinition>>;
  }
  /** Icon names for the files and folders a surface shows. A file name or
   * extension is claimed by the name of an icon, such as "file.rust", which
   * need not be defined by whoever claims it. */
  export interface IconAssociations {
    /** Exact file names, such as "Cargo.toml". */
    readonly files?: Readonly<Record<string, string>>;
    /** Extensions without the dot, any case, such as "rs" or "d.ts". The
     * longest extension of a file wins. */
    readonly extensions?: Readonly<Record<string, string>>;
    /** Exact folder names, such as "src". A folder icon name may have a
     * `.open` variant, such as "folder.src.open", used when expanded. */
    readonly folders?: Readonly<Record<string, string>>;
  }
  /**
   * Icons are identified by flat dotted names such as "file", "folder.open",
   * or "symbol". For one name the first of these that defines it wins: an
   * override, the active pack (the `icons.pack` setting), the defaults (the
   * native ones, then names packages `define`), and then a generic fallback
   * icon, so an unknown name is not an error. Registrations and selection
   * repaint every window; the latest registration of an override or pack
   * name wins, and disposal or teardown reveals the previous one.
   */
  export const icons: Readonly<{
    /** Define a lifecycle-owned default icon for a name your package
     * introduces; a pack or override may still restyle it.
     * @throws TypeError for an invalid name or definition, an unknown Lucide
     * glyph, or `"original"` with `lucide`; HostError with DuplicateIcon
     * (details: name) when the name already has a default, or Cancelled. */
    define(name: string, definition: IconDefinition): Promise<void>;
    /** Replace one icon above every pack, mainly for personal config.
     * @throws TypeError as define; HostError with Cancelled. */
    override(name: string, definition: IconDefinition): Promise<Disposable>;
    /** Claim icon names for file names, extensions, and folder names. A file
     * paints its first name that has a definition: the name claimed for its
     * file name, for its extension, `file.<languageId>` for its language,
     * then "file"; a folder paints its claimed name, then "folder", in the
     * `.open` form of each when expanded. The latest claim of a pattern wins,
     * and disposal or teardown reveals the previous one.
     * @throws TypeError for invalid names; HostError with Cancelled. */
    associate(associations: IconAssociations): Promise<Disposable>;
    /** Register a lifecycle-owned icon pack; the latest registration of a
     * name defines it.
     * @throws TypeError as define; HostError with Cancelled. */
    registerPack(pack: IconPack): Promise<Disposable>;
    /** Every registered pack name, sorted. */
    listPacks(): Promise<readonly string[]>;
  }>;
  /**
   * The icon a surface paints: an icon name such as `file` or `symbol`, or
   * `{ file }` or `{ folder }` with a file or folder name, which resolves
   * through the icon associations and the active pack when painted, so it
   * follows changes to them. A tree paints an expanded row's icon in its
   * `.open` form (`X.open` before `X`) when one is defined. An unknown name
   * paints a fallback icon.
   */
  export type IconRef = string | { readonly file: string } | { readonly folder: string };
}
