//! Application settings: one in-memory store of values that personal config
//! and extensions write and native views read.
//!
//! Every writer shares the same entries, so a later write to a key and scope
//! replaces an earlier one regardless of who made it, and lifecycle teardown
//! removes no values. A scope is a set of facts that must all match the
//! context of a read; resolution picks the matching entry with the most facts
//! and breaks ties by the latest write. When nothing matches, the definition's
//! default applies.
//!
//! A definition gives a key its type, default, and description. Native keys
//! are defined when the store is created; extension definitions belong to the
//! lifecycle that made them. Values written before their key is defined are
//! kept as raw JSON and validated when the definition arrives. An undefined key
//! is inert: its values are kept but resolve to nothing.

use std::{collections::HashMap, marker::PhantomData};

use serde_json::Value;

use knot_protocol::{
    ExtensionKey,
    arguments::{
        ArgumentValue, NamedTypes, ValueReader, decode_field, expect_record, field_type,
        object_type,
    },
    declarations::DecodeError,
};

use crate::{folder_config::OwnerScope, resource::ResourceUri};

/// Base text size in pixels of editors and terminals.
pub const FONT_SIZE: Setting<f64> = Setting::new("font.size");
/// Primary font family of editors, text inputs, and terminals.
pub const FONT_FAMILY: Setting<String> = Setting::new("font.family");
/// Families tried for glyphs the primary family lacks.
pub const FONT_FALLBACKS: Setting<Vec<String>> = Setting::new("font.fallbacks");
/// Base font weight, 100 to 900.
pub const FONT_WEIGHT: Setting<f64> = Setting::new("font.weight");
/// Row height of editors and terminals as a multiple of the font's height.
pub const FONT_LINE_HEIGHT: Setting<f64> = Setting::new("font.lineHeight");
/// Whether the `calt` and `liga` OpenType features are on.
pub const FONT_LIGATURES: Setting<bool> = Setting::new("font.ligatures");
/// OpenType features applied after `font.ligatures`.
pub const FONT_FEATURES: Setting<Vec<String>> = Setting::new("font.features");
/// Columns per tab stop in editor views.
pub const EDITOR_TAB_SIZE: Setting<i64> = Setting::new("editor.tabSize");
/// Columns per indentation level, or `"tabSize"` to follow `editor.tabSize`.
pub const EDITOR_INDENT_SIZE: Setting<IntegerOrText> = Setting::new("editor.indentSize");
/// Whether indenting inserts spaces rather than a tab, unless the document's
/// own indentation shows otherwise.
pub const EDITOR_INSERT_SPACES: Setting<bool> = Setting::new("editor.insertSpaces");
pub const EDITOR_DETECT_INDENTATION: Setting<bool> = Setting::new("editor.detectIndentation");
/// Whether typing an opening bracket or quote inserts its closer, and typing
/// or deleting that closer steps over or deletes the pair.
pub const EDITOR_AUTO_CLOSING_BRACKETS: Setting<bool> = Setting::new("editor.autoClosingBrackets");
/// Whether typing an opening bracket or quote over a selection wraps it.
pub const EDITOR_AUTO_SURROUND: Setting<bool> = Setting::new("editor.autoSurround");
/// Whether editor views wrap long lines at the viewport width.
pub const EDITOR_SOFT_WRAP: Setting<bool> = Setting::new("editor.softWrap");
pub const EDITOR_RULERS: Setting<Vec<i64>> = Setting::new("editor.rulers");
/// Whether editor views scroll until the last row is the first visible one.
pub const EDITOR_SCROLL_BEYOND_LAST_LINE: Setting<bool> =
    Setting::new("editor.scrollBeyondLastLine");
/// Line numbers in the editor gutter: `on`, `off`, or `relative`.
pub const EDITOR_LINE_NUMBERS: Setting<String> = Setting::new("editor.lineNumbers");
/// Which spaces and tabs editors mark: `none`, `selection`, `trailing`, or `all`.
pub const EDITOR_RENDER_WHITESPACE: Setting<String> = Setting::new("editor.renderWhitespace");
/// Whether an editor a package embeds in its view shows a gutter.
pub const EDITOR_GUTTER: Setting<bool> = Setting::new("editor.gutter");
/// Whether the editor gutter has a fold lane.
pub const EDITOR_FOLDING: Setting<bool> = Setting::new("editor.folding");
/// How many lines revealing above or below a hidden fold shows.
pub const EDITOR_FOLD_REVEAL_LINES: Setting<i64> = Setting::new("editor.foldRevealLines");
/// When the fold lane shows chevrons on foldable lines: `mouseover` or `always`.
pub const EDITOR_SHOW_FOLDING_CONTROLS: Setting<String> =
    Setting::new("editor.showFoldingControls");
/// Whether saving trims trailing whitespace: `off`, `modified`, or `all`.
pub const FILES_TRIM_TRAILING_WHITESPACE: &str = "files.trimTrailingWhitespace";
/// Whether saving ends a non-empty file with a line terminator.
pub const FILES_INSERT_FINAL_NEWLINE: &str = "files.insertFinalNewline";
/// Names and patterns of entries file listings and walks never show.
pub const FILES_HIDDEN: &str = "files.hidden";
/// Extra patterns of entries that listings mark ignored and walks skip.
pub const FILES_IGNORED: &str = "files.ignored";
/// Whether `.gitignore`, `.ignore`, and the Git excludes files mark entries ignored.
pub const FILES_RESPECT_GITIGNORE: &str = "files.respectGitignore";
/// Whether open documents are watched for changes made outside Knot.
pub const FILES_WATCH_DOCUMENTS: &str = "files.watchDocuments";
/// Whether a clean document reloads when its file changes, rather than asking.
pub const FILES_AUTO_RELOAD: &str = "files.autoReload";
/// Whether a document saves itself when its editor loses Knot-side focus.
pub const FILES_AUTO_SAVE_ON_FOCUS_CHANGE: &str = "files.autoSave.onFocusChange";
/// Whether every unsaved document saves when a Knot window stops being active.
pub const FILES_AUTO_SAVE_ON_WINDOW_CHANGE: &str = "files.autoSave.onWindowChange";
/// Milliseconds without an edit after which a document saves itself; 0 disables it.
pub const FILES_AUTO_SAVE_AFTER_DELAY: &str = "files.autoSave.afterDelay";
/// Which appearance's theme applies: `dark`, `light`, or `system`.
pub const THEME_MODE: &str = "theme.mode";
/// The theme name used in dark mode.
pub const THEME_DARK: &str = "theme.dark";
/// The theme name used in light mode.
pub const THEME_LIGHT: &str = "theme.light";
/// The icon pack that restyles icons; empty means no pack.
pub const ICONS_PACK: &str = "icons.pack";
/// The keymap preset that supplies default bindings.
pub const KEYMAP_PRESET: &str = "keymap.preset";
/// Whether documents browsed from the explorer and search open as previews.
pub const WORKBENCH_PREVIEW_TABS: &str = "workbench.previewTabs";
/// Whether a reopened file's editor gets back its last selection, scroll, and folds.
pub const WORKBENCH_RESTORE_VIEW_STATE: &str = "workbench.restoreViewState";
/// Where the bottom dock sits: `contained` between the side docks or `full` width.
pub const WORKBENCH_BOTTOM_DOCK_LAYOUT: &str = "workbench.bottomDockLayout";
/// Whether windows show the tool stripes on the left and right edges.
pub const WORKBENCH_TOOL_STRIPES: &str = "workbench.toolStripes";
/// Whether windows show the status bar.
pub const STATUS_BAR_VISIBLE: &str = "statusBar.visible";
/// Whether editors of files show the breadcrumb strip above their text.
pub const BREADCRUMBS_VISIBLE: &str = "breadcrumbs.visible";
/// Whether breadcrumb segments show an icon before their label.
pub const BREADCRUMBS_ICONS: &str = "breadcrumbs.icons";
/// IDs of status items the bar skips.
pub const STATUS_BAR_HIDDEN_ITEMS: &str = "statusBar.hiddenItems";
/// Whether notices pop up as cards in the window.
pub const NOTIFICATIONS_POPUPS: &str = "notifications.popups";
/// Whether notices that ask for it reach the system's notification center
/// while Knot is not the active app.
pub const NOTIFICATIONS_SYSTEM: &str = "notifications.system";
/// The window corner or edge popups stack from: `bottomRight`, `bottomLeft`,
/// `topRight`, `topLeft`, or `topCenter`.
pub const NOTIFICATIONS_POSITION: &str = "notifications.position";
/// Seconds before an auto-dismissed popup hides.
pub const NOTIFICATIONS_TIMEOUT: &str = "notifications.timeout";
/// How many popups show at once.
pub const NOTIFICATIONS_MAX_VISIBLE: &str = "notifications.maxVisible";
/// Seconds before a message hides.
pub const MESSAGES_TIMEOUT: &str = "messages.timeout";
/// Where a window paints its message: `statusBar`, `editor`, or `off`.
pub const MESSAGES_PLACEMENT: &str = "messages.placement";
/// Whether new terminals report mouse input to the running program.
pub const TERMINAL_MOUSE_REPORTING_ENABLED: &str = "terminal.mouseReportingEnabled";
/// Whether Esc in a terminal focuses the editor instead of reaching the shell.
/// The cursor shape new terminals start with: `block`, `bar`, `underline`, or
/// `hollow`.
pub const TERMINAL_CURSOR_STYLE: &str = "terminal.cursorStyle";

/// The prefix of the settings that override a theme's chrome values; the rest
/// of a key is a `theme::CHROME_KEYS` name.
pub const CHROME_PREFIX: &str = "chrome.";
/// A chrome setting's value while the theme decides.
pub const CHROME_FOLLOWS_THEME: i64 = -1;
/// The match styles the picker, input completion, and `completion.match` use,
/// in order: `prefix`, `substring`, `flex`, or `orderless`.
pub const COMPLETION_STYLES: &str = "completion.styles";
/// Whether typing opens the editor's completion list by itself.
pub const COMPLETION_AUTO: &str = "completion.auto";
/// Milliseconds of no typing before typing a word opens the completion list.
pub const COMPLETION_DELAY: &str = "completion.delay";
/// Whether a picker reopens with the query it last held in the workspace.
pub const PICKER_RESTORE_QUERY: &str = "picker.restoreQuery";
/// Package names that startup and Restart Extension keep from loading.
pub const EXTENSIONS_DISABLED: &str = "extensions.disabled";

/// The value type a definition accepts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, knot_protocol::declarations::HostArguments)]
pub enum SettingType {
    Boolean,
    Integer,
    Number,
    String,
    /// A list of strings.
    Strings,
    /// A list of integers.
    Integers,
    /// An integer or a string, such as a size or a name standing for one.
    IntegerOrString,
}

impl SettingType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::String => "string",
            Self::Strings => "strings",
            Self::Integers => "integers",
            Self::IntegerOrString => "integerOrString",
        }
    }

    pub fn accepts(self, value: &Value) -> bool {
        match self {
            Self::Boolean => value.is_boolean(),
            Self::Integer => value.is_i64(),
            Self::Number => value.is_number(),
            Self::String => value.is_string(),
            Self::Strings => value
                .as_array()
                .is_some_and(|items| items.iter().all(Value::is_string)),
            Self::Integers => value
                .as_array()
                .is_some_and(|items| items.iter().all(Value::is_i64)),
            Self::IntegerOrString => value.is_i64() || value.is_string(),
        }
    }
}

/// A native setting's key, typed by the values it holds.
pub struct Setting<T> {
    key: &'static str,
    value: PhantomData<fn() -> T>,
}

impl<T> Setting<T> {
    const fn new(key: &'static str) -> Self {
        Self {
            key,
            value: PhantomData,
        }
    }

    /// The key that configuration and extensions use.
    pub const fn key(&self) -> &'static str {
        self.key
    }
}

/// A Rust type that a [`SettingType`] stands for.
pub trait SettingValue: Sized {
    const TYPE: SettingType;

    /// The value `json` holds, or `None` when [`Self::TYPE`] rejects it.
    fn read(json: &Value) -> Option<Self>;

    fn write(self) -> Value;
}

impl SettingValue for bool {
    const TYPE: SettingType = SettingType::Boolean;

    fn read(json: &Value) -> Option<Self> {
        json.as_bool()
    }

    fn write(self) -> Value {
        self.into()
    }
}

impl SettingValue for i64 {
    const TYPE: SettingType = SettingType::Integer;

    fn read(json: &Value) -> Option<Self> {
        json.as_i64()
    }

    fn write(self) -> Value {
        self.into()
    }
}

impl SettingValue for f64 {
    const TYPE: SettingType = SettingType::Number;

    fn read(json: &Value) -> Option<Self> {
        json.as_f64()
    }

    fn write(self) -> Value {
        self.into()
    }
}

impl SettingValue for String {
    const TYPE: SettingType = SettingType::String;

    fn read(json: &Value) -> Option<Self> {
        json.as_str().map(str::to_owned)
    }

    fn write(self) -> Value {
        self.into()
    }
}

impl SettingValue for Vec<String> {
    const TYPE: SettingType = SettingType::Strings;

    fn read(json: &Value) -> Option<Self> {
        json.as_array()?.iter().map(String::read).collect()
    }

    fn write(self) -> Value {
        self.into()
    }
}

impl SettingValue for Vec<i64> {
    const TYPE: SettingType = SettingType::Integers;

    fn read(json: &Value) -> Option<Self> {
        json.as_array()?.iter().map(i64::read).collect()
    }

    fn write(self) -> Value {
        self.into()
    }
}

/// An integer, or a name standing for one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IntegerOrText {
    Integer(i64),
    Text(String),
}

impl SettingValue for IntegerOrText {
    const TYPE: SettingType = SettingType::IntegerOrString;

    fn read(json: &Value) -> Option<Self> {
        i64::read(json)
            .map(Self::Integer)
            .or_else(|| String::read(json).map(Self::Text))
    }

    fn write(self) -> Value {
        match self {
            Self::Integer(value) => value.write(),
            Self::Text(value) => value.write(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingDefinition {
    pub key: String,
    pub value_type: SettingType,
    pub default: Value,
    pub description: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingOwner {
    Native,
    Extension(ExtensionKey),
}

/// Facts about where a value applies, or about the context reading it. An
/// absent fact in a write's scope matches any context; an absent fact in a
/// read's context matches only scopes that leave it absent too.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SettingsScope {
    /// A document's effective language ID.
    pub language: Option<String>,
    /// A native surface kind (`editor`, `terminal`) or a contributed view ID.
    pub view: Option<String>,
    /// A document's UUID, as text. Entries carrying it belong to the document
    /// and are dropped when it is released.
    pub document: Option<String>,
    /// In a write's scope, a glob over normalized document paths; in a read's
    /// context, the document's normalized path.
    pub path: Option<String>,
    /// In a read's context, the resource the language defaults of a folder
    /// configuration must reach; writes leave it absent.
    pub resource: Option<ResourceUri>,
}

/// A scope from JavaScript, which never tells the resource.
impl ArgumentValue for SettingsScope {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        Ok(Self {
            language: decode_field(reader, "language")?,
            view: decode_field(reader, "view")?,
            document: decode_field(reader, "document")?,
            path: decode_field(reader, "path")?,
            resource: None,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let fields = ["language", "view", "document", "path"]
            .map(|name| field_type::<Option<String>>(types, name, false));
        types.declare("SettingsScope", object_type(&fields))
    }
}

impl SettingsScope {
    fn fact_count(&self) -> usize {
        usize::from(self.language.is_some())
            + usize::from(self.view.is_some())
            + usize::from(self.document.is_some())
            + usize::from(self.path.is_some())
    }

    /// The scope's facts for a message, `every context` when it has none.
    pub fn describe(&self) -> String {
        let facts = [
            ("language", &self.language),
            ("view", &self.view),
            ("document", &self.document),
            ("path", &self.path),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.as_ref().map(|value| format!("{name} {value}")))
        .collect::<Vec<_>>();
        if facts.is_empty() {
            "every context".into()
        } else {
            facts.join(", ")
        }
    }

    /// Whether every fact but `path` matches; `path` needs its compiled glob.
    fn matches_facts(&self, context: &SettingsScope) -> bool {
        fn fact(scope: &Option<String>, context: &Option<String>) -> bool {
            scope.is_none() || scope == context
        }
        fact(&self.language, &context.language)
            && fact(&self.view, &context.view)
            && fact(&self.document, &context.document)
    }
}

/// A path glob compiled for matching normalized document paths, where `*`
/// stays within one folder and `**` crosses folders.
fn compile_path_glob(pattern: &str) -> Result<globset::GlobMatcher, SettingsError> {
    globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|error| SettingsError::InvalidPath(error.to_string()))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettingsError {
    /// The key is already defined by native code or a live lifecycle.
    DuplicateSetting,
    /// A definition's default, or a write to a defined key, has the wrong type.
    TypeMismatch { expected: SettingType },
    /// A language default names a key nothing defines.
    UndefinedSetting,
    /// A scope's `path` is not a valid glob.
    InvalidPath(String),
}

struct Definition {
    definition: SettingDefinition,
    owner: SettingOwner,
}

struct Entry {
    scope: SettingsScope,
    /// The scope's `path` glob, compiled once.
    path: Option<globset::GlobMatcher>,
    value: Value,
    sequence: u64,
}

impl Entry {
    fn matches(&self, context: &SettingsScope) -> bool {
        self.scope.matches_facts(context)
            && match (&self.path, &context.path) {
                (None, _) => true,
                (Some(glob), Some(path)) => glob.is_match(path),
                (Some(_), None) => false,
            }
    }
}

/// A value a language registration supplies for its language.
struct LanguageDefault {
    owner: ExtensionKey,
    /// The language registration that supplied it; a later one wins.
    registration: u64,
    language: String,
    value: Value,
}

pub struct SettingsStore {
    definitions: HashMap<String, Definition>,
    entries: HashMap<String, Vec<Entry>>,
    /// Per key, the defaults language registrations supply. They resolve like
    /// an entry scoped to one language that loses to any entry with as many
    /// facts, and the registering lifecycle owns them.
    language_defaults: HashMap<String, Vec<LanguageDefault>>,
    /// The roots of the folder configurations, whose language defaults reach
    /// only resources below them.
    owners: OwnerScope,
    next_sequence: u64,
}

impl Default for SettingsStore {
    fn default() -> Self {
        let mut store = Self {
            definitions: HashMap::new(),
            entries: HashMap::new(),
            language_defaults: HashMap::new(),
            owners: OwnerScope::default(),
            next_sequence: 0,
        };
        for definition in native_definitions() {
            store
                .define(SettingOwner::Native, definition)
                .expect("native setting definitions are valid and distinct");
        }
        store
    }
}

fn native<T: SettingValue>(
    setting: Setting<T>,
    default: T,
    description: &str,
) -> SettingDefinition {
    SettingDefinition {
        key: setting.key.into(),
        value_type: T::TYPE,
        default: default.write(),
        description: description.into(),
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn native_definitions() -> Vec<SettingDefinition> {
    let text = |key: &str, default: &str, description: &str| SettingDefinition {
        key: key.into(),
        value_type: SettingType::String,
        default: default.into(),
        description: description.into(),
    };
    vec![
        native(FONT_SIZE, 14., "Text size in pixels; scope it to { view: \"terminal\" } to size terminals separately"),
        native(FONT_FAMILY, crate::typography::DEFAULT_FAMILY.into(), "Primary font family of editors, text inputs, and terminals; scope it to { view: \"terminal\" } or a language to vary it"),
        native(FONT_FALLBACKS, strings(crate::typography::DEFAULT_FALLBACKS), "Font families tried for glyphs the primary family lacks"),
        native(FONT_WEIGHT, 400., "Base font weight from 100 to 900; bold text stays at 700"),
        native(FONT_LINE_HEIGHT, 1.2, "Row height of editors and terminals as a multiple of the font's ascent plus descent, from 0.8 to 3"),
        native(FONT_LIGATURES, true, "Form ligatures; false turns off the calt and liga OpenType features"),
        native(FONT_FEATURES, Vec::new(), "OpenType features applied after font.ligatures: \"ss01\" turns one on, \"-calt\" off, \"cv05=2\" sets a value"),
        native(EDITOR_TAB_SIZE, 4, "Columns per tab stop in editor views; a document whose text shows a clear width gets its own value"),
        native(EDITOR_INDENT_SIZE, IntegerOrText::Text("tabSize".into()), "Columns per indentation level, or \"tabSize\" to follow editor.tabSize; with tabs, a level narrower than a tab stop indents with spaces"),
        native(EDITOR_INSERT_SPACES, true, "Indent with spaces rather than tabs; a document whose text shows a clear style gets its own value"),
        native(EDITOR_DETECT_INDENTATION, true, "Detect a document's indentation style and width from its text when it opens"),
        native(EDITOR_AUTO_CLOSING_BRACKETS, true, "Insert the closer of a typed bracket or quote where the language allows, and step over or delete it with the opener"),
        native(EDITOR_AUTO_SURROUND, true, "Wrap the selection when typing an opening bracket or quote over it"),
        native(EDITOR_SOFT_WRAP, false, "Wrap long lines at the viewport width; Toggle Soft Wrap sets it for one document"),
        native(EDITOR_RULERS, Vec::new(), "Columns where editors draw a vertical guide behind the text"),
        native(EDITOR_SCROLL_BEYOND_LAST_LINE, true, "Let editors scroll until the last line is the first one visible"),
        native(EDITOR_LINE_NUMBERS, "on".into(), "Line numbers in the editor gutter: \"on\", \"off\", or \"relative\" to number lines by their distance from the cursor"),
        native(EDITOR_RENDER_WHITESPACE, "trailing".into(), "Which spaces and tabs editors mark with dots and arrows: \"none\", \"selection\", \"trailing\" (plus the selection), or \"all\""),
        native(EDITOR_GUTTER, true, "Show the gutter in editors that packages embed in their views; documents always show theirs"),
        native(EDITOR_FOLDING, true, "Show the fold lane in the editor gutter"),
        native(EDITOR_FOLD_REVEAL_LINES, 20, "Lines that revealing above or below a hidden fold shows"),
        native(EDITOR_SHOW_FOLDING_CONTROLS, "mouseover".into(), "When the fold lane shows chevrons on foldable lines: \"mouseover\" while the pointer is over the gutter, or \"always\"; collapsed folds always show one"),
        text(
            FILES_TRIM_TRAILING_WHITESPACE,
            "modified",
            "Trim trailing spaces and tabs when saving, never on the cursor's line: \"modified\" for the lines changed from the version-control baseline, \"all\" for every line, or \"off\"",
        ),
        SettingDefinition {
            key: FILES_INSERT_FINAL_NEWLINE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "End a non-empty file with a line terminator when saving".into(),
        },
        SettingDefinition {
            key: FILES_HIDDEN.into(),
            value_type: SettingType::Strings,
            default: Value::Array(
                crate::files::DEFAULT_HIDDEN
                    .iter()
                    .map(|name| Value::String((*name).into()))
                    .collect(),
            ),
            description: "Gitignore-style patterns of entries that file listings and walks never show".into(),
        },
        SettingDefinition {
            key: FILES_IGNORED.into(),
            value_type: SettingType::Strings,
            default: Value::Array(Vec::new()),
            description: "Gitignore-style patterns of entries that listings mark ignored and walks skip, in addition to the repository ignore files".into(),
        },
        SettingDefinition {
            key: FILES_RESPECT_GITIGNORE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Treat entries that .gitignore, .ignore, .git/info/exclude, and the global Git excludes file match as ignored".into(),
        },
        SettingDefinition {
            key: FILES_WATCH_DOCUMENTS.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Watch open documents for changes made outside Knot and reload clean ones".into(),
        },
        SettingDefinition {
            key: FILES_AUTO_RELOAD.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Reload a clean document whose file changed outside Knot instead of asking".into(),
        },
        SettingDefinition {
            key: FILES_AUTO_SAVE_ON_FOCUS_CHANGE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Save a document when its editor loses focus to another tab, pane, tool window, or editor".into(),
        },
        SettingDefinition {
            key: FILES_AUTO_SAVE_ON_WINDOW_CHANGE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Save every unsaved document when a Knot window stops being active".into(),
        },
        SettingDefinition {
            key: FILES_AUTO_SAVE_AFTER_DELAY.into(),
            value_type: SettingType::Integer,
            default: 15000.into(),
            description: "Milliseconds without an edit after which a document saves itself; 0 disables it".into(),
        },
        text(
            THEME_MODE,
            "dark",
            "Which theme applies: \"dark\", \"light\", or \"system\" to follow the system appearance",
        ),
        text(THEME_DARK, "Knot Islands Dark", "The theme used in dark mode"),
        text(THEME_LIGHT, "Knot Islands Light", "The theme used in light mode"),
        text(
            ICONS_PACK,
            "",
            "The name of the icon pack that restyles icons; empty uses the default icons",
        ),
        text(
            KEYMAP_PRESET,
            "knot",
            "The keymap preset that supplies default key bindings",
        ),
        SettingDefinition {
            key: WORKBENCH_PREVIEW_TABS.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Open documents browsed from the explorer or search, and diffs, as preview tabs that the next preview replaces".into(),
        },
        SettingDefinition {
            key: WORKBENCH_RESTORE_VIEW_STATE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Reopen a file with the selection, scroll position, and folds its last editor had".into(),
        },
        text(
            WORKBENCH_BOTTOM_DOCK_LAYOUT,
            "contained",
            "Where the bottom dock sits: \"contained\" under the center between the side docks, or \"full\" across the window width under them",
        ),
        SettingDefinition {
            key: WORKBENCH_TOOL_STRIPES.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Show a stripe of tool buttons on the left and right window edges".into(),
        },
        SettingDefinition {
            key: STATUS_BAR_VISIBLE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Show the status bar below the workbench".into(),
        },
        SettingDefinition {
            key: BREADCRUMBS_VISIBLE.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Show the path of a file above its editor's text".into(),
        },
        SettingDefinition {
            key: BREADCRUMBS_ICONS.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Show an icon before each breadcrumb segment".into(),
        },
        SettingDefinition {
            key: STATUS_BAR_HIDDEN_ITEMS.into(),
            value_type: SettingType::Strings,
            default: Value::Array(Vec::new()),
            description: "IDs of status bar items the bar skips; hidden items keep running".into(),
        },
        SettingDefinition {
            key: NOTIFICATIONS_POPUPS.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Show notices as popup cards; with false they are only recorded".into(),
        },
        SettingDefinition {
            key: NOTIFICATIONS_SYSTEM.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Send the notices that ask for it, such as a terminal's or a failed push, to the system's notification center while Knot is not the active app".into(),
        },
        text(
            NOTIFICATIONS_POSITION,
            "bottomRight",
            "Where popups stack from: \"bottomRight\", \"bottomLeft\", \"topRight\", \"topLeft\", or \"topCenter\"",
        ),
        SettingDefinition {
            key: NOTIFICATIONS_TIMEOUT.into(),
            value_type: SettingType::Number,
            default: 8.into(),
            description: "Seconds before a popup that dismisses itself hides".into(),
        },
        SettingDefinition {
            key: MESSAGES_TIMEOUT.into(),
            value_type: SettingType::Number,
            default: 4.into(),
            description: "Seconds before a message about a command's outcome hides".into(),
        },
        text(
            MESSAGES_PLACEMENT,
            "editor",
            "Where messages show: \"statusBar\", \"editor\", or \"off\"",
        ),
        SettingDefinition {
            key: NOTIFICATIONS_MAX_VISIBLE.into(),
            value_type: SettingType::Integer,
            default: 3.into(),
            description: "How many popups show at once; the rest collapse into a count".into(),
        },
        SettingDefinition {
            key: TERMINAL_MOUSE_REPORTING_ENABLED.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Report mouse input to the program in new terminals; the toggle still flips it per session".into(),
        },
        text(
            TERMINAL_CURSOR_STYLE,
            "block",
            "The cursor shape new terminals start with: \"block\", \"bar\", \"underline\", or \"hollow\"; a program's own shape still wins",
        ),
    ]
    .into_iter()
    .chain(crate::theme::CHROME_KEYS.iter().map(|chrome| SettingDefinition {
        key: format!("{CHROME_PREFIX}{}", chrome.key),
        value_type: SettingType::Number,
        default: CHROME_FOLLOWS_THEME.into(),
        description: format!(
            "{} From {} to {}; -1 follows the theme",
            chrome.description, chrome.min, chrome.max
        ),
    }))
    .chain([
        SettingDefinition {
            key: COMPLETION_STYLES.into(),
            value_type: SettingType::Strings,
            default: Value::Array(vec!["prefix".into(), "flex".into()]),
            description: "How pickers and completion lists match, in order: prefix, substring, flex, or orderless".into(),
        },
        SettingDefinition {
            key: COMPLETION_AUTO.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Open the editor's completion list while typing; Show Completions still opens it".into(),
        },
        SettingDefinition {
            key: COMPLETION_DELAY.into(),
            value_type: SettingType::Integer,
            default: 30.into(),
            description: "Milliseconds of no typing before typing a word opens the completion list; a provider's trigger character opens it at once".into(),
        },
        SettingDefinition {
            key: PICKER_RESTORE_QUERY.into(),
            value_type: SettingType::Boolean,
            default: true.into(),
            description: "Reopen a picker with the query it last held in the workspace, selected so typing replaces it".into(),
        },
        SettingDefinition {
            key: EXTENSIONS_DISABLED.into(),
            value_type: SettingType::Strings,
            default: Value::Array(Vec::new()),
            description: "Names of packages, bundled or installed, that do not load; set it in pre-init, before packages start".into(),
        },
    ])
    .collect()
}

impl SettingsStore {
    /// Define a key and validate the values already stored for it. Returns the
    /// scopes of values dropped because they do not match the type.
    pub fn define(
        &mut self,
        owner: SettingOwner,
        definition: SettingDefinition,
    ) -> Result<Vec<SettingsScope>, SettingsError> {
        if self.definitions.contains_key(&definition.key) {
            return Err(SettingsError::DuplicateSetting);
        }
        let value_type = definition.value_type;
        if !value_type.accepts(&definition.default) {
            return Err(SettingsError::TypeMismatch {
                expected: value_type,
            });
        }
        let mut dropped = Vec::new();
        if let Some(entries) = self.entries.get_mut(&definition.key) {
            entries.retain(|entry| {
                let keep = value_type.accepts(&entry.value);
                if !keep {
                    dropped.push(entry.scope.clone());
                }
                keep
            });
        }
        self.definitions
            .insert(definition.key.clone(), Definition { definition, owner });
        Ok(dropped)
    }

    /// Remove every definition one lifecycle made, keeping their values.
    pub fn remove_lifecycle(&mut self, owner: ExtensionKey) -> bool {
        let before = self.definitions.len();
        let owner = SettingOwner::Extension(owner);
        self.definitions
            .retain(|_, definition| definition.owner != owner);
        self.definitions.len() != before
    }

    pub fn set_owner_scope(&mut self, owners: OwnerScope) {
        self.owners = owners;
    }

    /// Supply `values` as the defaults of `language` for one registration, or
    /// none: the first key that is undefined or whose value does not fit its
    /// definition rejects the call, naming the key.
    pub fn add_language_defaults(
        &mut self,
        owner: ExtensionKey,
        registration: u64,
        language: &str,
        values: Vec<(String, Value)>,
    ) -> Result<(), (String, SettingsError)> {
        self.check_language_defaults(&values)?;
        for (key, value) in values {
            self.language_defaults
                .entry(key)
                .or_default()
                .push(LanguageDefault {
                    owner,
                    registration,
                    language: language.to_owned(),
                    value,
                });
        }
        Ok(())
    }

    /// Check that language defaults name defined keys with fitting values.
    pub fn check_language_defaults(
        &self,
        values: &[(String, Value)],
    ) -> Result<(), (String, SettingsError)> {
        for (key, value) in values {
            if !self.definitions.contains_key(key) {
                return Err((key.clone(), SettingsError::UndefinedSetting));
            }
            self.check(key, value)
                .map_err(|error| (key.clone(), error))?;
        }
        Ok(())
    }

    /// Remove the defaults one language registration supplied. Returns the
    /// keys they set.
    pub fn remove_language_defaults(
        &mut self,
        owner: ExtensionKey,
        registration: u64,
    ) -> Vec<String> {
        self.drop_language_defaults(|default| {
            default.owner == owner && default.registration == registration
        })
    }

    /// Remove the defaults every registration of one lifecycle supplied.
    /// Returns the keys they set.
    pub fn remove_lifecycle_language_defaults(&mut self, owner: ExtensionKey) -> Vec<String> {
        self.drop_language_defaults(|default| default.owner == owner)
    }

    fn drop_language_defaults(
        &mut self,
        matches: impl Fn(&LanguageDefault) -> bool,
    ) -> Vec<String> {
        let mut keys = Vec::new();
        self.language_defaults.retain(|key, defaults| {
            let before = defaults.len();
            defaults.retain(|default| !matches(default));
            if defaults.len() != before {
                keys.push(key.clone());
            }
            !defaults.is_empty()
        });
        keys
    }

    pub fn definition(&self, key: &str) -> Option<&SettingDefinition> {
        self.definitions
            .get(key)
            .map(|definition| &definition.definition)
    }

    /// Whether one lifecycle owns any definition.
    pub fn has_lifecycle(&self, owner: ExtensionKey) -> bool {
        let owner = SettingOwner::Extension(owner);
        self.definitions
            .values()
            .any(|definition| definition.owner == owner)
    }

    /// Check that `value` fits `key`'s definition, if it has one.
    pub fn check(&self, key: &str, value: &Value) -> Result<(), SettingsError> {
        match self.definitions.get(key) {
            Some(definition) if !definition.definition.value_type.accepts(value) => {
                Err(SettingsError::TypeMismatch {
                    expected: definition.definition.value_type,
                })
            }
            _ => Ok(()),
        }
    }

    /// Write the value for exactly `key` and `scope`, as the latest write.
    pub fn set(
        &mut self,
        key: &str,
        value: Value,
        scope: SettingsScope,
    ) -> Result<(), SettingsError> {
        self.check(key, &value)?;
        let path = scope.path.as_deref().map(compile_path_glob).transpose()?;
        self.next_sequence += 1;
        let entries = self.entries.entry(key.to_owned()).or_default();
        entries.retain(|entry| entry.scope != scope);
        entries.push(Entry {
            scope,
            path,
            value,
            sequence: self.next_sequence,
        });
        Ok(())
    }

    /// Write every value in `values` at `scope`, or none: the first value
    /// that does not fit its definition rejects the whole call, naming its
    /// key.
    pub fn set_all(
        &mut self,
        values: Vec<(String, Value)>,
        scope: &SettingsScope,
    ) -> Result<Vec<String>, (String, SettingsError)> {
        if let Some(pattern) = &scope.path
            && let Err(error) = compile_path_glob(pattern)
        {
            let key = values.first().map(|(key, _)| key.clone());
            return Err((key.unwrap_or_default(), error));
        }
        for (key, value) in &values {
            self.check(key, value)
                .map_err(|error| (key.clone(), error))?;
        }
        let mut keys = Vec::with_capacity(values.len());
        for (key, value) in values {
            self.set(&key, value, scope.clone())
                .expect("checked setting value");
            keys.push(key);
        }
        Ok(keys)
    }

    /// Remove the value for exactly `key` and `scope`. Returns false when
    /// there was none.
    pub fn reset(&mut self, key: &str, scope: &SettingsScope) -> bool {
        let Some(entries) = self.entries.get_mut(key) else {
            return false;
        };
        let before = entries.len();
        entries.retain(|entry| &entry.scope != scope);
        entries.len() != before
    }

    /// The values scoped to exactly the document with this UUID (no language
    /// or view fact), defined or not, ordered by key.
    pub fn document_values(&self, document: &str) -> Vec<(String, Value)> {
        let mut values: Vec<(String, Value)> = self
            .entries
            .iter()
            .flat_map(|(key, entries)| {
                entries
                    .iter()
                    .filter(|entry| {
                        entry.scope.document.as_deref() == Some(document)
                            && entry.scope.language.is_none()
                            && entry.scope.view.is_none()
                    })
                    .map(|entry| (key.clone(), entry.value.clone()))
            })
            .collect();
        values.sort_by(|a, b| a.0.cmp(&b.0));
        values
    }

    /// Drop every entry scoped to the document with this UUID.
    pub fn release_document(&mut self, document: &str) {
        for entries in self.entries.values_mut() {
            entries.retain(|entry| entry.scope.document.as_deref() != Some(document));
        }
    }

    /// The value of a defined `key` for `context`, or its default when no
    /// entry matches. `None` for an undefined key.
    pub fn get(&self, key: &str, context: &SettingsScope) -> Option<&Value> {
        let definition = &self.definitions.get(key)?.definition;
        Some(self.find(key, context).unwrap_or(&definition.default))
    }

    /// The value of a native setting for `context`.
    pub fn value<T: SettingValue>(&self, setting: Setting<T>, context: &SettingsScope) -> T {
        self.get(setting.key, context)
            .and_then(T::read)
            .unwrap_or_else(|| panic!("{} is a native setting of its type", setting.key))
    }

    /// Write a native setting's value for exactly `scope`, whose `path`, if
    /// any, must be a valid glob.
    pub fn set_value<T: SettingValue>(
        &mut self,
        setting: Setting<T>,
        value: T,
        scope: SettingsScope,
    ) {
        self.set(setting.key, value.write(), scope)
            .unwrap_or_else(|error| panic!("{} rejects its own type: {error:?}", setting.key));
    }

    /// The matching entry's value for `context`, ignoring the definition's
    /// default. `None` for an undefined key or when no entry matches. A
    /// language default stands in for an entry scoped to the context's
    /// language that loses to every entry with one fact or more.
    pub fn find(&self, key: &str, context: &SettingsScope) -> Option<&Value> {
        if !self.definitions.contains_key(key) {
            return None;
        }
        let entry = self
            .entries
            .get(key)
            .into_iter()
            .flatten()
            .filter(|entry| entry.matches(context))
            .max_by_key(|entry| (entry.scope.fact_count(), entry.sequence));
        if entry.is_some_and(|entry| entry.scope.fact_count() >= 1) {
            return entry.map(|entry| &entry.value);
        }
        let default = context.language.as_deref().and_then(|language| {
            self.language_defaults
                .get(key)
                .into_iter()
                .flatten()
                .filter(|default| default.language == language)
                .filter(|default| {
                    let owner = default.owner;
                    self.owners.applies_to(owner, context.resource.as_ref())
                })
                .max_by_key(|default| default.registration)
        });
        default
            .map(|default| &default.value)
            .or(entry.map(|entry| &entry.value))
    }
}

#[cfg(test)]
mod tests;
