//! Typed messages exchanged between extension runtimes and the editor host.
//!
//! These types intentionally carry only Knot concepts. They form the transport
//! boundary that extension isolates use to ask the foreground editor to access
//! native state; neither side exposes V8, gpui, or Rust editor-model objects.

extern crate self as knot_protocol;

pub mod answers;
pub mod arguments;
pub mod contributions;
pub mod declarations;

use std::{borrow::Borrow, collections::BTreeMap, fmt, ops::Range, sync::Arc};

/// An extension-owned identity, opaque outside the host boundary.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtensionId(u64);

impl ExtensionId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// A request identity, unique within an extension's lifetime.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RequestId(u64);

impl RequestId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
}

/// An identity for one loaded extension lifetime.
///
/// Reusing an [`ExtensionId`] for a later load does not reuse this value.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtensionLifecycleId(u64);

impl ExtensionLifecycleId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
}

/// Identifies one load of an extension.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ExtensionKey {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
}

impl ExtensionKey {
    pub const fn new(extension: ExtensionId, lifecycle: ExtensionLifecycleId) -> Self {
        Self {
            extension,
            lifecycle,
        }
    }
}

/// An opaque identity for one extension command registration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct CommandRegistrationId(u64);

impl CommandRegistrationId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// A Knot-owned identity for one live view instance.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ViewId(u64);

impl ViewId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// An opaque identity for one command invocation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct CommandInvocationId(u64);

impl CommandInvocationId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// An opaque identity for one buffer-change subscription.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct BufferSubscriptionId(u64);

impl BufferSubscriptionId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// An opaque identity for one tree data-provider registration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct TreeProviderRegistrationId(u64);

impl TreeProviderRegistrationId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// An opaque identity for one extension-provider registration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ProviderRegistrationId(u64);

impl ProviderRegistrationId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// An opaque identity for one consumer's binding to a contract registration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct ContractClientId(u64);

impl ContractClientId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// An opaque reference to an editor buffer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct BufferHandle(u64);

impl BufferHandle {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

/// The stable, globally unique name of a command definition.
#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize,
)]
#[serde(transparent)]
pub struct CommandName(String);

impl AsRef<str> for CommandName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for CommandName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CommandName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl From<String> for CommandName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl From<&str> for CommandName {
    fn from(name: &str) -> Self {
        Self(name.into())
    }
}

/// One JSON-compatible value carried as an explicit command argument.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum CommandArgumentValue {
    #[default]
    Null,
    Boolean(bool),
    Number(f64),
    String(String),
    Array(Vec<Self>),
    Object(BTreeMap<String, Self>),
}

impl From<serde_json::Value> for CommandArgumentValue {
    fn from(value: serde_json::Value) -> Self {
        use serde_json::Value;
        match value {
            Value::Null => Self::Null,
            Value::Bool(boolean) => Self::Boolean(boolean),
            Value::Number(number) => Self::Number(number.as_f64().expect("a JSON number")),
            Value::String(text) => Self::String(text),
            Value::Array(items) => Self::Array(items.into_iter().map(Self::from).collect()),
            Value::Object(fields) => Self::Object(
                fields
                    .into_iter()
                    .map(|(key, value)| (key, value.into()))
                    .collect(),
            ),
        }
    }
}

fn no_arguments() -> CommandArgumentValue {
    CommandArgumentValue::Null
}

/// A semantic command independent of its invocation source and native adapter.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
pub struct Command {
    pub name: CommandName,
    #[argument(default)]
    pub arguments: CommandArgumentValue,
}

/// One ordered keymap change captured from a JavaScript turn.
#[derive(Clone, Debug, PartialEq)]
pub enum KeybindingMutation {
    Set {
        key: String,
        view: Option<String>,
        context: Option<String>,
        command: Option<Command>,
    },
    Remove {
        key: String,
        view: Option<String>,
        context: Option<String>,
    },
    /// Route committed text in matching views to a command, or mask a lower
    /// text binding with `None`.
    SetText {
        view: Option<String>,
        context: Option<String>,
        command: Option<CommandName>,
    },
    RemoveText {
        view: Option<String>,
        context: Option<String>,
    },
    Invalid(String),
}

/// Ordered native keymap mutations admitted after one JavaScript turn.
#[derive(Clone, Debug, PartialEq)]
pub struct KeybindingArguments {
    pub mutations: Vec<KeybindingMutation>,
}

impl declarations::HostArguments for KeybindingArguments {
    fn decode(_: &mut dyn declarations::ArgumentReader) -> Result<Self, declarations::DecodeError> {
        Err(declarations::DecodeError::Type(
            "keybinding batches require native turn admission",
        ))
    }
}

/// The stable result of attempting to invoke a command.
#[derive(
    Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[argument(tag = "kind")]
pub enum CommandOutcome {
    Completed,
    Unavailable,
    InvalidTarget,
    InvalidArgument { message: String },
    Cancelled,
    HandlerFailure { message: String },
}

/// The private routing result for a command requested by JavaScript.
///
/// Same-runtime commands are returned to the requesting isolate for a nested
/// handler call. All other routes settle through the dispatcher before the
/// host responds.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommandInvokeDispatch {
    Outcome {
        outcome: CommandOutcome,
    },
    Inline {
        invocation: CommandInvocationId,
        registration: CommandRegistrationId,
    },
}

/// A half-open range in UTF-8 byte offsets.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
#[argument(check = ByteRange::check)]
pub struct ByteRange {
    pub start_byte_offset: usize,
    pub end_byte_offset: usize,
}

impl ByteRange {
    fn check(&self) -> Result<(), declarations::DecodeError> {
        if self.start_byte_offset > self.end_byte_offset {
            return Err(declarations::DecodeError::out_of_range(
                "must not end before it starts",
            ));
        }
        Ok(())
    }
}

/// One replacement expressed in pre-commit buffer coordinates.
#[derive(
    Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub struct TextEdit {
    pub range: ByteRange,
    pub text: String,
}

/// One semantic editor contribution supplied by an extension. The
/// decoration and gutter mark each name a theme color key.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub struct EditorContribution {
    pub range: ByteRange,
    pub decoration: Option<Decoration>,
    pub gutter: Option<GutterMark>,
    pub command: Option<ContributionCommand>,
    /// How the range differs from the version-control baseline, when the
    /// contribution marks a change.
    #[serde(default)]
    pub change: Option<ContributionChange>,
    /// Text drawn beside the range that is not in the buffer.
    #[serde(default)]
    pub virtual_text: Option<VirtualText>,
}

/// Text a contribution draws that is not in the buffer: `text` on one line,
/// with the byte range and style of each styled piece.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualText {
    pub text: String,
    #[serde(default)]
    pub styles: Vec<StyledRange>,
    pub placement: VirtualTextPlacement,
    /// Plain text a tooltip shows while the pointer is over the text.
    #[serde(default)]
    pub hover: Option<String>,
}

/// Where virtual text draws: among the characters, before the range's start
/// or after its end, after the content of the range's last line, or at the
/// text area's right edge on that line's last row.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub enum VirtualTextPlacement {
    Before,
    After,
    EndOfLine,
    RightAligned,
}

/// How a contribution's range differs from the version-control baseline.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub enum ContributionChange {
    Added,
    Modified,
    Removed,
}

/// The command a click on a contribution runs; `arguments` is an object, to
/// which the host adds the contribution's current `range`.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionCommand {
    pub name: String,
    pub arguments: BTreeMap<String, CommandArgumentValue>,
}

impl From<&str> for ContributionCommand {
    fn from(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            arguments: BTreeMap::new(),
        }
    }
}

/// How a contribution marks the gutter, in the color of a theme key.
#[derive(
    Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
#[argument(check = GutterMark::check)]
pub struct GutterMark {
    pub color: String,
    pub style: GutterStyle,
    /// Plain text a tooltip shows while the pointer is over the mark.
    #[serde(default)]
    pub hover: Option<String>,
}

impl GutterMark {
    pub fn new(color: &str, style: GutterStyle) -> Self {
        Self {
            color: color.to_owned(),
            style,
            hover: None,
        }
    }
}

/// What a gutter mark draws: a dot on the range's first line, a bar along
/// every line of the range, or a wedge on the boundary above the range.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub enum GutterStyle {
    Dot,
    Bar,
    Deletion,
}

/// How a contribution paints its range, in the color of a theme key.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decoration {
    pub color: String,
    pub style: DecorationStyle,
    /// The weight and slant of the characters of an `underline`, `wavy`, or
    /// `text` decoration.
    #[serde(default)]
    pub font: FontFace,
}

impl Decoration {
    pub fn new(color: &str, style: DecorationStyle) -> Self {
        Self {
            color: color.to_owned(),
            style,
            font: FontFace::default(),
        }
    }
}

/// What a decoration draws: a background behind its text, a band across its
/// whole lines, a straight underline, a wavy one, or its text in the color.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub enum DecorationStyle {
    Background,
    Line,
    Underline,
    Wavy,
    Text,
}

/// The weight and slant of text; unset keeps its surface's own.
#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize,
)]
#[serde(rename_all = "camelCase")]
pub struct FontFace {
    /// From 100 to 900; 700 is bold.
    #[serde(default)]
    pub weight: Option<u16>,
    #[serde(default)]
    pub italic: bool,
}

/// How a piece of text draws over its surface's own style.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextStyle {
    /// The theme color key of the characters.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub font: FontFace,
    #[serde(default)]
    pub underline: bool,
    /// A line through the characters, in their color.
    #[serde(default)]
    pub strikethrough: bool,
}

/// A styled part of a text, by byte range.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyledRange {
    pub range: Range<usize>,
    pub style: TextStyle,
}

/// Whether a tree item can be expanded.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeCollapsibleState {
    #[default]
    None,
    Collapsed,
    Expanded,
}

/// The icon a surface paints. A name is an icon name; `file` and `folder` name
/// a file or folder, which the icon associations resolve at paint time.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum IconRef {
    Name(String),
    File { file: String },
    Folder { folder: String },
}

impl From<&str> for IconRef {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

/// One semantic command-backed action attached to a row, group, or frame.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
#[argument(check = TreeAction::check)]
pub struct TreeAction {
    pub label: String,
    pub command: String,
    #[argument(default)]
    pub arguments: CommandArgumentValue,
    /// The action then renders as an icon button.
    #[serde(default)]
    pub icon: Option<IconRef>,
    /// Offer the action only in the context menu.
    #[serde(default)]
    #[argument(default)]
    pub menu_only: bool,
    /// Context menu actions of one group sit together, groups in alphabetical
    /// order and ungrouped actions last, with a separator between groups.
    #[serde(default)]
    pub group: Option<String>,
    /// Within a group, lower values come first.
    #[serde(default)]
    #[argument(default)]
    pub order: f64,
    /// Show the action's button only while the row is pointed at or selected.
    #[serde(default)]
    #[argument(default)]
    pub show_on_hover: bool,
    /// A frame action's button draws pressed. In a menu, the entry draws a
    /// checkmark.
    #[serde(default)]
    #[argument(default)]
    pub toggled: bool,
}

impl TreeAction {
    fn check(&self) -> Result<(), declarations::DecodeError> {
        if self.order.fract() != 0. {
            return Err(declarations::DecodeError::invalid("must be an integer").within("order"));
        }
        Ok(())
    }
}

/// Whether a tree row is ordinary selectable content or a group header.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeItemKind {
    #[default]
    Item,
    Group,
}

/// How a group draws its title.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeGroupStyle {
    /// Small, uppercase, and muted, with a line above it after other rows.
    #[default]
    Caps,
    /// Bold in sentence case and the text color, its rows indented under it
    /// and its status text a count pill that gives way to the group's
    /// actions.
    Bold,
}

/// What a row's resource decoration colors.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeDecorationColor {
    /// The label and the badge.
    #[default]
    Label,
    /// Only the badge; the label keeps the row's color.
    Badge,
}

/// The resource a tree row stands for.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TreeResource {
    pub uri: String,
    pub kind: TreeResourceKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeResourceKind {
    File,
    Folder,
}

/// The resource a command acts on: the clicked tab's or row's, else the
/// focused tree's selected row's, else the focused editor's document.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CommandResource {
    pub uri: String,
    pub kind: CommandResourceKind,
}

/// A `Root` is a folder that is a root of the command's workspace.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandResourceKind {
    File,
    Folder,
    Root,
}

/// Renderer-neutral semantics for one extension-provided tree item.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeItem {
    pub id: String,
    pub label: String,
    /// Styled parts of `label`, sorted and apart, on char boundaries.
    #[serde(default)]
    pub label_styles: Vec<StyledRange>,
    #[serde(default)]
    pub description: Option<String>,
    /// Plain text shown while the pointer is over the row.
    #[serde(default)]
    pub tooltip: Option<String>,
    /// Muted text under the label; it wraps, and the row grows to fit it.
    #[serde(default)]
    pub detail: Option<String>,
    /// How many lines the detail may wrap over before it is cut off; without
    /// it the whole text shows.
    #[serde(default)]
    pub detail_max_lines: Option<u8>,
    /// An unknown name paints the fallback icon.
    #[serde(default)]
    pub icon: Option<IconRef>,
    #[serde(default)]
    pub collapsible_state: TreeCollapsibleState,
    #[serde(default)]
    pub command: Option<String>,
    /// Passed to the row's command with the gesture that activated it.
    #[serde(default = "no_arguments")]
    pub arguments: CommandArgumentValue,
    #[serde(default)]
    pub kind: TreeItemKind,
    /// How a group draws its title.
    #[serde(default)]
    pub group_style: TreeGroupStyle,
    /// The row can take the selection; arrows skip a row that cannot, and
    /// clicking it selects nothing.
    #[serde(default = "selectable")]
    pub selectable: bool,
    /// Set the row off as a header: a rounded band, and room above it unless
    /// it opens the tree.
    #[serde(default)]
    pub header: bool,
    /// Paint the row dimmed, as for an ignored file.
    #[serde(default)]
    pub muted: bool,
    /// Paint the label in a heavier weight, as for an unread entry.
    #[serde(default)]
    pub bold: bool,
    /// Show a spinner in place of the row's icon while its content loads.
    #[serde(default)]
    pub loading: bool,
    #[serde(default)]
    pub status_text: Option<String>,
    /// A key binding as `display_key` formats one, shown as a chip per key.
    #[serde(default)]
    pub keys: Option<String>,
    /// The theme color key of an icon that chooses no color.
    #[serde(default)]
    pub icon_color: Option<String>,
    /// The theme color key of the row's badge.
    #[serde(default)]
    pub badge: Option<String>,
    /// Texts in tinted pills: in the icon's slot for a row without an icon,
    /// after the status text for one with an icon.
    #[serde(default)]
    pub pills: Vec<PickerBadge>,
    /// The row's part of a graph drawn before its content, such as a commit
    /// graph.
    #[serde(default)]
    pub graph: Option<TreeGraph>,
    /// Muted texts at the row's end, one per column the view declares from
    /// the first.
    #[serde(default)]
    pub cells: Vec<String>,
    #[serde(default)]
    pub actions: Vec<TreeAction>,
    /// The row can be dragged onto a `drop_target` row of its tree.
    #[serde(default)]
    pub draggable: bool,
    /// A dragged row can be dropped onto this row.
    #[serde(default)]
    pub drop_target: bool,
    /// The resource the row stands for: commands invoked on the row act on
    /// it, and a `draggable` row with one can be dropped onto the editor
    /// area, which opens it.
    #[serde(default)]
    pub resource: Option<TreeResource>,
    /// Painted in place of the decoration of the row's resource.
    #[serde(default)]
    pub decoration: Option<ResolvedDecoration>,
    /// What the decoration colors.
    #[serde(default)]
    pub decoration_color: TreeDecorationColor,
}

/// What the badge of a resource's or a row's decoration shows.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Badge {
    /// The name of an icon in the icon registry.
    Icon(String),
    /// One or two grapheme clusters.
    Text(String),
}

/// What a surface paints for one resource or row.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ResolvedDecoration {
    pub color: Option<String>,
    pub badge: Option<Badge>,
    pub tooltip: Option<String>,
}

/// One row's part of a graph that runs down the rows: its dot, and the lines
/// through the upper and the lower half of the row.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TreeGraph {
    pub dot: TreeGraphDot,
    /// Lines from the row's top edge to its middle.
    #[serde(default)]
    pub above: Vec<TreeGraphLine>,
    /// Lines from the row's middle to its bottom edge.
    #[serde(default)]
    pub below: Vec<TreeGraphLine>,
}

/// A graph's dot at the middle of a row.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TreeGraphDot {
    /// Lanes count from 0 at the left.
    pub lane: u16,
    /// A theme color key.
    pub color: String,
}

/// A graph's line through half a row, from the lane at its upper end to the
/// lane at its lower end.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TreeGraphLine {
    pub from: u16,
    pub to: u16,
    /// A theme color key.
    pub color: String,
}

fn selectable() -> bool {
    true
}

/// Native content a contributed view definition provides in each window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewContentKind {
    Tree,
    /// A layout of views and controls the package describes and replaces
    /// per window.
    Layout,
    /// No content of its own: a tool window that holds the tabs opened into it.
    Container,
}

/// One scope tab of an extension picker.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
pub struct PickerTab {
    pub id: String,
    pub label: String,
    /// Shown in the empty query field while the tab is active.
    #[serde(default)]
    pub placeholder: Option<String>,
}

/// An option an extension picker shows beside its field, on or off; its
/// `onQuery` reads it with each query.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
pub struct PickerToggle {
    pub id: String,
    pub icon: IconRef,
    #[serde(default)]
    pub tooltip: Option<String>,
    /// Whether it starts on.
    #[serde(default)]
    #[argument(default)]
    pub toggled: bool,
}

/// One section of an extension picker: a group of rows under an optional
/// header.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
pub struct PickerSection {
    pub id: String,
    /// The header text; a section without one starts a new group with no
    /// header.
    #[serde(default)]
    pub label: Option<String>,
}

/// Text in a pill tinted with a theme color: a picker row's badge or one of a
/// tree row's pills.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
pub struct PickerBadge {
    pub text: String,
    /// A theme color key.
    pub color: String,
}

/// One action a picker offers on its rows. A row lists the IDs of the actions
/// it offers.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
pub struct PickerAction {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub icon: Option<IconRef>,
}

/// One selectable row offered to an extension picker.
#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub struct PickerItem {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub icon: Option<IconRef>,
    /// The picker opens with this row highlighted.
    #[serde(default)]
    #[argument(default)]
    pub selected: bool,
    /// The IDs of the tabs the row shows in; every tab when empty.
    #[serde(default)]
    #[argument(default)]
    pub tabs: Vec<String>,
    /// The ID of the section the row belongs to; the first section when
    /// absent.
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub badge: Option<PickerBadge>,
    /// The row is struck through and dimmed, and accepting it does nothing;
    /// its actions still work.
    #[serde(default)]
    #[argument(default)]
    pub disabled: bool,
    /// The IDs of the picker's actions the row offers, in order, starting
    /// with its default.
    #[serde(default)]
    #[argument(default)]
    pub actions: Vec<String>,
    /// Accepting the row opens a nested list in place of this one.
    #[serde(default)]
    #[argument(default)]
    pub opens: bool,
    /// The command accepting the row runs; the picker it shows stands in for
    /// the row's list.
    #[serde(default)]
    pub command: Option<String>,
}

/// A nested list a picker shows after a row opens it: the rows and
/// declarations of a picker, with `queried` when a callback answers each
/// query instead of `items`.
#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
#[argument(check = PickerLevel::check)]
pub struct PickerLevel {
    pub title: String,
    #[serde(default)]
    #[argument(default)]
    pub items: Vec<PickerItem>,
    #[serde(default)]
    #[argument(default)]
    pub queried: bool,
    #[serde(default)]
    #[argument(default)]
    pub tabs: Vec<PickerTab>,
    /// The ID of the tab that starts active; the first when absent.
    #[serde(default)]
    pub initial_tab: Option<String>,
    #[serde(default)]
    #[argument(default)]
    pub sections: Vec<PickerSection>,
    #[serde(default)]
    #[argument(default)]
    pub actions: Vec<PickerAction>,
}

/// One row a query-driven picker is given for a query: an item with the
/// UTF-16 code unit ranges of its label and description to highlight.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickerRow {
    #[serde(flatten)]
    pub item: PickerItem,
    #[serde(default)]
    pub label_matches: Option<Vec<[usize; 2]>>,
    #[serde(default)]
    pub description_matches: Option<Vec<[usize; 2]>>,
}

/// What a picker's `onQuery` answers: the rows, the sections they group
/// into, which replace the list's, the text under them, and the tab to show.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[argument(check = PickerAnswer::check)]
pub struct PickerAnswer {
    pub rows: Vec<PickerRow>,
    #[argument(default)]
    pub sections: Vec<PickerSection>,
    #[serde(default)]
    pub footer: Option<String>,
    /// The tab to switch to along with the rows.
    #[serde(default)]
    pub tab: Option<String>,
    /// Whether the callback may have a later answer to the same query, which
    /// replaces this one.
    #[serde(default)]
    #[argument(default)]
    pub more: bool,
    /// Whether the picker answers rows that open lists.
    #[argument(default)]
    #[serde(skip)]
    pub opens: bool,
}

/// Settled outcome of a picker interaction.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PickerResult {
    /// The row was accepted; `alternate` when accepted with the alternate
    /// accept key.
    Selected {
        id: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alternate: bool,
        /// The IDs of the rows opened to reach the list the row was in.
        #[serde(default)]
        path: Vec<String>,
    },
    /// An action was chosen on the row `id`.
    Action {
        id: String,
        action: String,
        /// The text of the field when the picker's rows were last shown.
        query: String,
        /// The IDs of the rows opened to reach the list the row was in.
        #[serde(default)]
        path: Vec<String>,
    },
    /// The alternate accept key on a picker that accepts its query: the
    /// field's text, the toggles that were on, and the highlighted row when
    /// the rows answered the field.
    Query {
        query: String,
        toggled: Vec<String>,
        highlighted: Option<String>,
        /// The IDs of the rows opened to reach the list shown.
        #[serde(default)]
        path: Vec<String>,
    },
    Dismissed,
}

/// One completion offered under a text input: accepting it replaces the
/// whole field with `value`.
#[derive(
    Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize, declarations::HostArguments,
)]
#[serde(rename_all = "camelCase")]
pub struct InputCompletion {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Right-aligned text.
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub icon: Option<IconRef>,
    /// UTF-16 code unit ranges of the label to highlight as matched.
    #[serde(default)]
    pub matches: Option<Vec<[usize; 2]>>,
    /// UTF-16 code unit ranges of the description to highlight as matched.
    #[serde(default)]
    pub description_matches: Option<Vec<[usize; 2]>>,
}

/// What a callback following a text field answers for one value: the message
/// shown under the field, and the completions of an input.
#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    declarations::HostArguments,
)]
pub struct FieldFeedback {
    pub message: Option<String>,
    #[argument(default)]
    pub items: Vec<InputCompletion>,
}

/// One candidate that matched a query: its index in the candidates passed and
/// the UTF-16 code unit ranges of the candidate that matched.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedCandidate {
    pub index: usize,
    pub ranges: Vec<[usize; 2]>,
}

/// Settled outcome of a text input interaction.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InputResult {
    /// `highlighted` is the index of the completion highlighted for the
    /// accepted text, when the caller's completions answered it.
    Accepted {
        value: String,
        highlighted: Option<usize>,
    },
    Dismissed,
}

/// Settled outcome of a confirmation interaction.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConfirmationResult {
    Confirmed,
    Dismissed,
}

/// Settled outcome of a native folder picker.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FolderPickerResult {
    Selected { uri: String },
    Dismissed,
}

/// The kind of a file API resource.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileKind {
    File,
    Directory,
}

/// The result of a `files.stat` of an existing resource.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct FileStat {
    pub kind: FileKind,
    /// Opaque text that changes when the file does; `None` for a directory.
    pub version: Option<String>,
}

/// One entry of a `files.list` result.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct FileEntry {
    pub uri: String,
    pub name: String,
    pub kind: FileKind,
    /// Whether the ignore policy ignores the entry.
    pub ignored: bool,
}

/// One file a `files.search` matched.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct FileSearchHit {
    pub uri: String,
    /// The searched directory the file was found in.
    pub directory: String,
    /// The path below `directory`, with `/` separators.
    pub path: String,
    pub name: String,
    /// The UTF-16 ranges of `path` that matched.
    pub ranges: Vec<[usize; 2]>,
}

/// The result of a `files.search`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct FileSearchResult {
    pub results: Vec<FileSearchHit>,
    /// Whether more files matched than the limit returned.
    pub more: bool,
}

/// One line a `files.searchText` matched.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TextSearchLine {
    /// The zero-based line number.
    pub line: usize,
    /// The line without its terminator.
    pub text: String,
    /// The UTF-16 ranges of `text` that matched.
    pub ranges: Vec<[usize; 2]>,
}

/// The matching lines of one file of a `files.searchText`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TextSearchFile {
    /// The file's resource; null for an open document that has none.
    pub uri: Option<String>,
    /// The identity of the open document that has no file, otherwise null.
    pub document: Option<String>,
    /// The searched directory the file was found in; null for a document
    /// without a file.
    pub directory: Option<String>,
    /// The path below `directory`, with `/` separators; the title of a
    /// document without a file.
    pub path: String,
    pub lines: Vec<TextSearchLine>,
}

/// The result of a `files.searchText`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TextSearchResult {
    pub files: Vec<TextSearchFile>,
    /// Whether more lines matched than the limit returned.
    pub more: bool,
}

/// One asynchronous child request issued by a native view instance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeChildrenRequest {
    pub registration: TreeProviderRegistrationId,
    pub window: String,
    pub view: ViewId,
    /// The key of the layout member that shows the tree, if it has one.
    pub key: Option<String>,
    pub parent_id: Option<String>,
    /// The last loaded child, to get the ones after it; none to get them from
    /// the first.
    pub after: Option<String>,
    /// How many children are loaded and should be answered again, if they
    /// still exist; zero leaves the length of a page to the provider.
    pub count: usize,
    pub generation: u64,
}

/// A recoverable tree-provider callback failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TreeProviderError {
    pub message: String,
}

/// The children a tree provider answered with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeChildrenPage {
    pub items: Vec<TreeItem>,
    /// Whether there are children after these.
    pub more: bool,
}

impl From<Vec<TreeItem>> for TreeChildrenPage {
    /// All the children there are.
    fn from(items: Vec<TreeItem>) -> Self {
        Self { items, more: false }
    }
}

/// One extension callback result returned to a native view instance.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeChildrenResponse {
    pub registration: TreeProviderRegistrationId,
    pub window: String,
    pub view: ViewId,
    pub parent_id: Option<String>,
    pub generation: u64,
    pub result: Result<TreeChildrenPage, TreeProviderError>,
}

/// One call of a provider method from another package, with the caller's
/// window and the JSON argument as text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderCallRequest {
    pub registration: ProviderRegistrationId,
    pub method: String,
    pub argument: String,
    pub window: Option<String>,
}

/// A provider method's JSON result as text, or the message of what it threw.
pub type ProviderCallResponse = Result<String, String>;

/// One call of the callback a command passed to a native surface it opened
/// (a picker, input, or inline tree edit), with the JSON argument as text.
/// Its response is a [`ProviderCallResponse`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SurfaceCallbackRequest {
    /// The surface session the extension numbered when it opened the surface.
    pub session: u64,
    pub argument: String,
}

/// Discoverable live product targets, separate from command invocation authority.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTarget {
    pub window: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneTarget {
    pub window: WindowTarget,
    pub workbench: String,
    pub pane: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationTarget {
    pub pane: PaneTarget,
    pub tab: String,
    pub presentation: String,
}

/// One view inside a tab: the tab's root view or any view nested in it.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, declarations::HostArguments)]
#[serde(rename_all = "camelCase")]
pub struct ViewNodeTarget {
    pub window: WindowTarget,
    pub view: String,
}

/// A view of a tab's view tree.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewNodeInfo {
    pub target: ViewNodeTarget,
    /// `editor`, `terminal`, `diff`, or `tool`.
    pub kind: String,
    pub children: Vec<ViewNodeInfo>,
    /// An editor's document, none for a buffer outside document identity.
    pub document: Option<String>,
    /// An editor's buffer.
    pub buffer: Option<BufferHandle>,
    /// An editor's language ID.
    pub language: Option<String>,
    /// Whether an editor refuses edits.
    pub read_only: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DocumentKind {
    Untitled,
    Destination,
    Persisted,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInfo {
    pub id: String,
    pub title: String,
    pub kind: DocumentKind,
    pub resource_uri: Option<String>,
    pub dirty: bool,
    pub revision: u64,
    pub buffer: BufferHandle,
    /// The document's registered language ID, explicit or detected, or
    /// `plaintext`.
    pub language: String,
    /// The indentation the document's settings resolve to.
    pub indentation: IndentationInfo,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IndentationStyle {
    Spaces,
    Tabs,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndentationInfo {
    pub style: IndentationStyle,
    /// Columns per indentation level.
    pub indent_size: usize,
    /// Columns a tab displays.
    pub tab_size: usize,
}

/// A palette-visible command as extensions list it.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandInfo {
    pub name: String,
    pub title: String,
    pub description: Option<String>,
    /// Search hints that are not part of the title.
    pub keywords: Vec<String>,
    /// The command's icon name, if it has one.
    pub icon: Option<String>,
    /// The key binding to show, formatted for display.
    pub key: Option<String>,
    /// Whether the command shows a picker the palette shows in place.
    pub opens: bool,
}

/// A registered language as extensions see it.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageInfo {
    pub id: String,
    pub name: String,
    pub grammar: String,
    pub file_extensions: Vec<String>,
    pub file_names: Vec<String>,
    pub interpreters: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SurfaceKind {
    Document,
    Terminal,
    Composite,
    Tool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationInfo {
    pub target: PresentationTarget,
    pub kind: SurfaceKind,
    /// The tab's root view and, beneath it, the views it contains.
    pub root: ViewNodeInfo,
    pub document: Option<String>,
    pub buffer: Option<BufferHandle>,
    /// Stable contribution ID for a contributed tool surface.
    pub tool: Option<String>,
    /// A terminal's current directory as a file URI.
    pub directory: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneInfo {
    pub target: PaneTarget,
    pub tabs: Vec<PresentationInfo>,
    pub selected: PresentationTarget,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRootInfo {
    pub id: String,
    pub uri: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub window: WindowTarget,
    pub roots: Vec<WorkspaceRootInfo>,
    pub generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub target: WindowTarget,
    pub panes: Vec<PaneInfo>,
    pub current_target: Option<PresentationTarget>,
    /// The editor tab the status bar describes: the focused editor, else the
    /// last focused editor while its tab is shown, and none while a terminal
    /// has focus.
    pub status_target: Option<PresentationTarget>,
    /// The focused leaf view of the focused tab: the editor on the side of a
    /// diff that has focus. None for focus outside tabs.
    pub focused_view: Option<ViewNodeTarget>,
    /// The editor view a status display describes, at any depth: the focused
    /// editor view, else the last focused one while its tab is shown, and
    /// none while a terminal has focus.
    pub status_view: Option<ViewNodeTarget>,
    /// The identity of the document whose tab most recently had focus.
    pub last_focused_document: Option<String>,
    /// The views of the window's modal while one is open.
    pub modal: Option<ViewNodeInfo>,
    pub workspace: WorkspaceInfo,
}

/// A button on a notice, running a command.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeActionInfo {
    pub title: String,
    pub command: String,
    pub arguments: CommandArgumentValue,
}

/// One notice in the application's history.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeInfo {
    pub id: u64,
    pub message: String,
    pub title: Option<String>,
    /// `info`, `warning`, or `error`.
    pub severity: &'static str,
    pub auto_dismiss: bool,
    pub actions: Vec<NoticeActionInfo>,
    /// The window whose popup shows the notice; every window when none.
    pub target: Option<WindowTarget>,
    /// The package that raised the notice, or Knot for native ones.
    pub source: String,
    /// Milliseconds since the Unix epoch.
    pub time: u64,
    pub read: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationSnapshot {
    pub documents: Vec<DocumentInfo>,
    pub windows: Vec<WindowInfo>,
    /// The notice history, oldest first.
    pub notifications: Vec<NoticeInfo>,
    pub active_window: Option<WindowTarget>,
    pub active_target: Option<PresentationTarget>,
    /// Whether startup has committed its restored and requested windows.
    pub launched: bool,
}

/// Destination captured when a resource operation is admitted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DocumentDestination {
    Window(WindowTarget),
    Pane(PaneTarget),
    View(PresentationTarget),
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentPresentation {
    pub document: DocumentInfo,
    pub presentation: PresentationInfo,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PresentationCloseOutcome {
    Closed,
    Cancelled,
}

/// One lifecycle-owned application observer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct WorkbenchSubscriptionId(u64);
impl WorkbenchSubscriptionId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn value(self) -> u64 {
        self.0
    }
}

/// One lifecycle-owned observer of a setting key.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct SettingsSubscriptionId(u64);
impl SettingsSubscriptionId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn value(self) -> u64 {
        self.0
    }
}

/// One lifecycle-owned file watch.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct WatchSubscriptionId(u64);
impl WatchSubscriptionId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn value(self) -> u64 {
        self.0
    }
}

/// One lifecycle-owned watch of a document's symbols.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub struct SymbolsSubscriptionId(u64);
impl SymbolsSubscriptionId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
    pub fn value(self) -> u64 {
        self.0
    }
}

/// A payload-free notification about a long-lived handle, of an editor
/// unless said otherwise.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorEvent {
    /// The handle's tab presentation is gone.
    Closed,
    /// The editor's selection changed since the last acknowledged notification.
    SelectionChanged,
    /// The user edited a field of one of the owner's bars since the last
    /// acknowledged notification.
    BarsEdited,
    /// Knot closed one of the owner's popovers since the last acknowledged
    /// notification.
    PopoversClosed,
    /// The user dismissed one of the owner's zones since the last
    /// acknowledged notification.
    ZonesClosed,
    /// The editor's folds changed since the last acknowledged notification.
    FoldsChanged,
    /// A layout changed the editor's viewport since the last acknowledged
    /// notification.
    ViewportChanged,
    /// Knot closed a modal of the owner; the handle is the modal's.
    ModalClosed,
    /// The selection changed in instances of a tree since the last
    /// acknowledged notification; the handle is the view registration's.
    TreeSelectionChanged,
    /// A tool window was shown or hidden in a window since the last
    /// acknowledged notification; the handle is the view registration's.
    ViewShownChanged,
}
impl EditorEvent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::SelectionChanged => "selection",
            Self::BarsEdited => "bars",
            Self::PopoversClosed => "popovers",
            Self::ZonesClosed => "zones",
            Self::FoldsChanged => "folds",
            Self::ViewportChanged => "viewport",
            Self::ModalClosed => "modal",
            Self::TreeSelectionChanged => "treeSelection",
            Self::ViewShownChanged => "viewShown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationEvent {
    pub sequence: u64,
    #[serde(flatten)]
    pub change: ApplicationChange,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ApplicationChange {
    DocumentOpened {
        document: DocumentInfo,
    },
    DocumentChanged {
        document: DocumentInfo,
    },
    /// A document's file changed, as Save As and renames do; `document` is
    /// as it is now and `from` the URI it had, absent for an untitled one.
    DocumentMoved {
        document: DocumentInfo,
        from: Option<String>,
    },
    DocumentClosed {
        document: String,
    },
    WindowOpened {
        window: WindowInfo,
    },
    WindowClosed {
        window: WindowTarget,
    },
    PresentationsChanged {
        window: WindowInfo,
    },
    WorkspaceChanged {
        workspace: WorkspaceInfo,
    },
    ActiveTargetChanged {
        active_window: Option<WindowTarget>,
        active_target: Option<PresentationTarget>,
    },
    /// The window's captured layout changed after its view-state debounce.
    ViewStateChanged {
        window: WindowTarget,
    },
    /// A notice was added, read, dismissed, or cleared; carries the history.
    NotificationsChanged {
        notifications: Vec<NoticeInfo>,
    },
    /// Startup committed its restored and requested windows; sent once.
    Launched,
    /// A folder trust decision was made, changed, or forgotten.
    TrustChanged,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchObservation {
    pub subscription: WorkbenchSubscriptionId,
    pub snapshot: ApplicationSnapshot,
    pub watermark: u64,
}

/// Owned identity of a provider whose queued mutations precede disposal acknowledgement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderIdentity {
    Tree(TreeProviderRegistrationId),
    Named(ProviderRegistrationId),
}

/// Authority metadata shared by foreground capability implementations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestContext {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub id: RequestId,
    pub invocation: Option<CommandInvocationId>,
}

impl HostRequest {
    pub fn context(&self) -> RequestContext {
        RequestContext {
            extension: self.extension,
            lifecycle: self.lifecycle,
            id: self.id,
            invocation: self.invocation,
        }
    }
}

/// A request sent by one extension runtime to the editor foreground owner.
#[derive(Clone, Debug, PartialEq)]
pub struct HostRequest {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub id: RequestId,
    pub invocation: Option<CommandInvocationId>,
    pub operation: declarations::DeclaredRequest,
}

/// A reply sent back to the extension runtime for one [`HostRequest`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostResponse {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub id: RequestId,
    pub result: Result<declarations::DeclaredResponse, declarations::HostFailure>,
}

/// Opaque presentation authority shared by one admitted command tree.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandCapture {
    pub authority: CommandInvocationId,
    pub window: String,
    pub view: Option<String>,
    /// The captured tab presentation, when the command was captured on a tab.
    pub view_target: Option<Box<PresentationTarget>>,
    /// Stable contribution ID for a captured contributed tool, when any.
    pub tool: Option<String>,
    /// The resource the command acts on, when any.
    pub resource: Option<CommandResource>,
    /// Whether the captured presentation is a document editor.
    pub editor: bool,
    /// The leaf view that had focus in the tab, whose editor the command acts
    /// on.
    pub focused_view: Option<Box<ViewNodeTarget>>,
    /// The views above the focused leaf, its parent first and the tab's root
    /// view last.
    pub view_chain: Vec<ViewNodeTarget>,
    /// The editor view of the center's active tab, the editor a command acts
    /// on while focus is outside the center.
    pub active_editor: Option<Box<ViewNodeTarget>>,
}

/// A foreground-authorized command invocation routed to its extension owner.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandInvocation {
    pub id: CommandInvocationId,
    /// The command's name, for logged failures.
    pub name: CommandName,
    pub registration: CommandRegistrationId,
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub arguments: CommandArgumentValue,
    pub capture: Option<Box<CommandCapture>>,
}

/// Immutable UTF-16 snapshot storage shared across isolates and externalized by V8.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotText(pub Arc<[u16]>);

impl SnapshotText {
    pub fn from_utf8(text: &str) -> Self {
        Self(text.encode_utf16().collect::<Vec<_>>().into())
    }

    pub fn to_utf8(&self) -> String {
        String::from_utf16(&self.0).expect("snapshot UTF-16 is well formed")
    }
}

/// A snapshot of one requested UTF-8 byte range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextSnapshot {
    pub text: SnapshotText,
    pub range: ByteRange,
    pub revision: u64,
}

/// The matches of a buffer search and the revision it searched.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindResult {
    pub revision: u64,
    pub matches: Vec<ByteRange>,
    pub more: bool,
}

/// A half-open range of 0-based line indices.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LineRange {
    pub start: u32,
    pub end: u32,
}

/// One changed region of a diff: the old lines replaced by the new lines.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub old: LineRange,
    pub new: LineRange,
    /// The changed byte ranges inside the old lines, when inner changes were
    /// requested and the hunk replaces lines on both sides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_ranges: Option<Vec<ByteRange>>,
    /// The changed byte ranges inside the new lines, like `old_ranges`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_ranges: Option<Vec<ByteRange>>,
}

/// The hunks that turn the old text into the new, with the revision of each
/// side that was a buffer.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffResult {
    pub hunks: Vec<DiffHunk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_revision: Option<u64>,
}

/// What a buffer replacement did: the revision after it, how many matches it
/// replaced, and whether more followed them.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceResult {
    pub revision: u64,
    pub count: u64,
    pub more: bool,
}

/// The class of a word segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WordKind {
    Word,
    Separator,
    Space,
}

/// The unit double-click selects at an offset.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordSegment {
    pub range: ByteRange,
    pub kind: WordKind,
}

/// One committed editor-visible buffer change in pre-commit coordinates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BufferChange {
    pub buffer: BufferHandle,
    pub before_revision: u64,
    pub revision: u64,
    pub edits: Vec<TextEdit>,
}

#[cfg(test)]
mod tests {
    use super::{
        ByteRange, Command, CommandArgumentValue, CommandInvocationId, CommandInvokeDispatch,
        CommandOutcome, CommandRegistrationId, TextEdit, TreeItem,
    };

    #[test]
    fn tree_item_tooltip_round_trips_and_defaults_to_none() {
        let item: TreeItem = serde_json::from_str(
            r#"{"id":"a","label":"a","tooltip":"/work/a","collapsibleState":"none"}"#,
        )
        .unwrap();
        assert_eq!(item.tooltip.as_deref(), Some("/work/a"));
        let json = serde_json::to_string(&item).unwrap();
        assert_eq!(serde_json::from_str::<TreeItem>(&json).unwrap(), item);
        let bare: TreeItem =
            serde_json::from_str(r#"{"id":"a","label":"a","collapsibleState":"none"}"#).unwrap();
        assert_eq!(bare.tooltip, None);
    }

    #[test]
    fn command_round_trips_json_compatible_arguments() {
        let command = Command {
            name: "editor.insert".into(),
            arguments: CommandArgumentValue::Object(
                [
                    ("enabled".into(), CommandArgumentValue::Boolean(true)),
                    (
                        "options".into(),
                        CommandArgumentValue::Array(vec![
                            CommandArgumentValue::Null,
                            CommandArgumentValue::Number(3.5),
                        ]),
                    ),
                    ("text".into(), CommandArgumentValue::String("λ".into())),
                ]
                .into(),
            ),
        };

        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap(),
            serde_json::json!({
                "name": "editor.insert",
                "arguments": {
                    "enabled": true,
                    "options": [null, 3.5],
                    "text": "λ"
                }
            })
        );
    }

    #[test]
    fn command_routing_and_outcomes_keep_their_wire_contract() {
        let dispatch = CommandInvokeDispatch::Inline {
            invocation: CommandInvocationId::new(13),
            registration: CommandRegistrationId::new(21),
        };
        assert_eq!(
            serde_json::to_value(dispatch).unwrap(),
            serde_json::json!({
                "kind": "inline",
                "invocation": 13,
                "registration": 21,
            })
        );
        assert_eq!(
            serde_json::to_value(CommandOutcome::InvalidArgument {
                message: "expected string".into(),
            })
            .unwrap(),
            serde_json::json!({
                "kind": "invalidArgument",
                "message": "expected string",
            })
        );
    }

    #[test]
    fn edits_and_host_errors_keep_their_wire_contract() {
        let edit = TextEdit {
            range: ByteRange {
                start_byte_offset: 2,
                end_byte_offset: 5,
            },
            text: "λ".into(),
        };
        assert_eq!(
            serde_json::to_value(edit).unwrap(),
            serde_json::json!({
                "range": { "startByteOffset": 2, "endByteOffset": 5 },
                "text": "λ",
            })
        );
    }
}
