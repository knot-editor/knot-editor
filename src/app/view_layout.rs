//! The layout of views a package describes, which composite tabs and editor
//! popovers share: a toolbar of command buttons over rows, columns, and tabs
//! of editors, trees, and web views.
//!
//! A [`Layout`] owns the views of its members. Each is an ordinary view, so
//! commands, keymaps, and editor-driven packages work in it as anywhere else.
//! A keyed member keeps its view when the package replaces the layout.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::ops::Range;
use std::rc::Rc;

use gpui::{prelude::*, *};
use knot_model::workbench::DocumentId;
use knot_protocol::{
    Command, CommandArgumentValue, IconRef, ViewId,
    arguments::{
        ArgumentValue, NamedTypes, ValueReader, decode_field, decode_field_or_default,
        expect_record,
    },
    declarations::{DecodeError, HostArguments},
};

use super::convert::ThemePaint as _;
use super::design_system;
use super::editor::EditorView;
use super::icons::{AppIcon, Spinner, ref_definition};
use super::layout_sizes;
use super::model::Buffer;
use super::theme::{color, theme};
use super::tooltip::tooltip;
use super::tree_view::TreeView;
use super::view_controls::{ControlItem, ControlsView, RowAlign, with_choice};
use super::view_tree::{ViewKind, ViewNode, ViewTree as _};
use super::web_view::WebView;
use super::workbench::{CommandView, ExtensionView};
use super::zoom;
use knot_model::editor::popovers::Extent;
use knot_model::focus_stops::{FocusMember, FocusStop, initial_focus, step_focus};

/// An icon button of a composite's toolbar, which runs a command with the
/// composite as its target.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ToolbarButton {
    /// The tooltip.
    pub label: String,
    /// Absent for a badge.
    #[serde(default)]
    pub icon: Option<IconRef>,
    pub command: String,
    #[serde(default)]
    pub arguments: CommandArgumentValue,
    /// Shown pressed.
    #[serde(default)]
    pub toggled: Toggled,
    /// Shown dimmed, and does nothing when clicked.
    #[serde(default)]
    pub disabled: bool,
    /// A label that runs nothing, in place of a button.
    #[serde(default)]
    pub badge: Option<ToolbarBadge>,
    /// Flexible space that pushes the items after it to the right.
    #[serde(default)]
    pub spacer: bool,
}

/// A button, a badge, or a spacer, told apart by the fields it has.
impl ArgumentValue for ToolbarButton {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        let label_only = Self {
            label: String::new(),
            icon: None,
            command: String::new(),
            arguments: CommandArgumentValue::Null,
            toggled: Toggled::default(),
            disabled: false,
            badge: None,
            spacer: false,
        };
        if decode_field_or_default(reader, "spacer")? {
            return Ok(Self {
                spacer: true,
                ..label_only
            });
        }
        if let Some(badge) = decode_field::<Option<ToolbarBadge>>(reader, "badge")? {
            return Ok(Self {
                label: badge.text.clone(),
                badge: Some(badge),
                ..label_only
            });
        }
        Ok(Self {
            label: decode_field(reader, "label")?,
            icon: Some(decode_field(reader, "icon")?),
            command: decode_field(reader, "command")?,
            arguments: decode_field_or_default(reader, "arguments")?,
            toggled: decode_field_or_default(reader, "toggled")?,
            disabled: decode_field_or_default(reader, "disabled")?,
            ..label_only
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let badge = <ToolbarBadge as ArgumentValue>::typescript(types);
        let icon = IconRef::typescript(types);
        let toggled = Toggled::typescript(types);
        types.declare(
            "ToolbarButton",
            format!(
                "{{ spacer: true }} | {{ badge: {badge} }} | {{ label: string; icon: {icon}; command: string; arguments?: unknown; toggled?: {toggled} | null | undefined; disabled?: boolean | null | undefined }}"
            ),
        )
    }
}

/// When a toolbar button shows pressed: always or never, or while the view
/// with this ID is shown in the window.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum Toggled {
    Fixed(bool),
    View(ToggledView),
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToggledView {
    pub view: String,
}

impl ArgumentValue for Toggled {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if let Some(toggled) = reader.boolean() {
            return Ok(Self::Fixed(toggled));
        }
        if !reader.is_record() {
            return Err(DecodeError::invalid("must be a boolean or { view }"));
        }
        <ToggledView as ArgumentValue>::decode(reader).map(Self::View)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!(
            "boolean | {}",
            <ToggledView as ArgumentValue>::typescript(types)
        )
    }
}

impl Default for Toggled {
    fn default() -> Self {
        Self::Fixed(false)
    }
}

impl Toggled {
    /// Whether the button is pressed, given the IDs of the views shown.
    pub(crate) fn pressed(&self, shown: &BTreeSet<String>) -> bool {
        match self {
            Self::Fixed(on) => *on,
            Self::View(toggled) => shown.contains(&toggled.view),
        }
    }
}

/// Text in a pill tinted with a theme color.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(deny_unknown_fields)]
pub(crate) struct ToolbarBadge {
    pub text: String,
    /// A theme color key.
    pub color: String,
}

/// Runs the command of a clicked control with the window it was clicked in,
/// once the foreground is free, and says which commands its controls show
/// disabled.
#[derive(Clone)]
pub(crate) struct RunCommand {
    run: Rc<RunFn>,
    unavailable: Rc<UnavailableFn>,
}

type RunFn = dyn Fn(AnyWindowHandle, Command, &mut App) -> Option<super::running::Completion>;
type UnavailableFn = dyn Fn(AnyWindowHandle, &mut App) -> BTreeSet<String>;

impl RunCommand {
    /// `run` answers the command's completion when the command started;
    /// `unavailable` the commands whose condition is false for the controls'
    /// target.
    pub(crate) fn new(
        run: impl Fn(AnyWindowHandle, Command, &mut App) -> Option<super::running::Completion> + 'static,
        unavailable: impl Fn(AnyWindowHandle, &mut App) -> BTreeSet<String> + 'static,
    ) -> Self {
        Self {
            run: Rc::new(run),
            unavailable: Rc::new(unavailable),
        }
    }

    pub(crate) fn run(
        &self,
        window: AnyWindowHandle,
        command: Command,
        cx: &mut App,
    ) -> Option<super::running::Completion> {
        (self.run)(window, command, cx)
    }

    pub(crate) fn unavailable(&self, window: AnyWindowHandle, cx: &mut App) -> BTreeSet<String> {
        (self.unavailable)(window, cx)
    }
}

/// A command runner for a layout that has no controls.
pub(crate) fn ignore_commands() -> RunCommand {
    RunCommand::new(|_, _, _| None, |_, _| BTreeSet::new())
}

/// How much of a group's main axis a member takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LayoutSize {
    /// A share of the space the pixel members leave, in proportion to the
    /// other weights.
    Weight(f32),
    Pixels(f32),
    /// As much as the member's content takes, as the content lays itself out.
    Auto,
    /// As tall as the member's natural height, for a member of a column.
    Fit,
}

impl Default for LayoutSize {
    fn default() -> Self {
        Self::Weight(1.)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Arrangement {
    /// Members side by side.
    Row,
    /// Members stacked.
    Column,
    /// One member shown at a time, chosen from a strip of their titles.
    Tabs,
}

/// A strip that joins line ranges of two editors of the layout, keyed by
/// their members' keys, in color keys of the theme. It is not a view.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectorSpec {
    pub first: String,
    pub second: String,
    pub links: Vec<ConnectorLink>,
}

/// A band that joins lines of the first editor to lines of the second.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase")]
#[argument(check = ConnectorLink::check)]
pub(crate) struct ConnectorLink {
    pub first: Range<u32>,
    pub second: Range<u32>,
    /// The theme color key the band is filled with.
    pub color: String,
    /// The buttons the band shows while the pointer is over it.
    #[serde(default)]
    #[argument(default)]
    pub actions: Vec<ConnectorAction>,
}

impl ConnectorLink {
    fn check(&self) -> Result<(), DecodeError> {
        for (field, lines) in [("first", &self.first), ("second", &self.second)] {
            if lines.start > lines.end {
                return Err(DecodeError::invalid("must not end before it starts").within(field));
            }
        }
        for (index, action) in self.actions.iter().enumerate() {
            if self.actions[..index]
                .iter()
                .any(|earlier| earlier.edge == action.edge)
            {
                return Err(DecodeError::invalid("already has an action")
                    .within(&format!("actions[{index}].edge")));
            }
        }
        Ok(())
    }
}

/// An icon button at one edge of a band, which runs a command with the
/// composite as its target.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ConnectorAction {
    pub edge: ConnectorEdge,
    pub icon: IconRef,
    /// The tooltip.
    pub label: String,
    pub command: String,
    #[serde(default)]
    #[argument(default)]
    pub arguments: CommandArgumentValue,
}

/// The edge of a strip: the first editor's or the second's.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ConnectorEdge {
    First,
    Second,
}

/// How a layout takes its space.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Sizing {
    /// The layout fills the space it is given, and `pixels` are window
    /// pixels.
    Fill,
    /// The layout is as tall as its content, up to the space it is given,
    /// and `pixels` are logical pixels the zoom scales.
    Natural,
}

/// The lines an editor and the rows a tree of a layout sized to its content
/// show before scrolling, unless a member sets its own limit.
const DEFAULT_LIMIT: u32 = 12;

/// The most lines or rows a member's natural height counts: its own limit,
/// else the default one where the layout is sized to its content, and all of
/// them where it fills its place.
fn natural_limit(limit: Option<u32>, sizing: Sizing) -> usize {
    match (limit, sizing) {
        (Some(limit), _) => limit as usize,
        (None, Sizing::Natural) => DEFAULT_LIMIT as usize,
        (None, Sizing::Fill) => usize::MAX,
    }
}

/// How a member's slot takes its group's main axis.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SlotBasis {
    /// A share of the space left, in proportion to the other weights.
    Grow(f32),
    /// Exactly this many window pixels.
    Fixed(f32),
    /// This natural height, shrinking when the column has too little room.
    Natural(f32),
    /// What the content lays itself out to.
    Content,
}

/// The basis of a member sized `size` in a row or column of a layout sized
/// `sizing`. `pixels` scales a pixel size to window pixels and `natural` is
/// the member's natural height.
fn slot_basis(
    size: LayoutSize,
    row: bool,
    sizing: Sizing,
    pixels: impl FnOnce(f32) -> f32,
    natural: impl FnOnce() -> f32,
) -> SlotBasis {
    match size {
        LayoutSize::Fit if !row => SlotBasis::Natural(natural()),
        LayoutSize::Weight(_) if !row && sizing == Sizing::Natural => SlotBasis::Natural(natural()),
        LayoutSize::Weight(weight) => SlotBasis::Grow(weight),
        // A row's members have no natural width.
        LayoutSize::Fit => SlotBasis::Grow(1.),
        LayoutSize::Auto => SlotBasis::Content,
        LayoutSize::Pixels(size) => SlotBasis::Fixed(pixels(size)),
    }
}

/// The width of the line between a group's members.
const MEMBER_BORDER: f32 = design_system::size::LINE;

/// How wide a connector is unless its member sets a size.
pub(crate) const CONNECTOR_WIDTH: f32 = design_system::connector::WIDTH;

/// A command a part of the layout runs, with the layout's holder as its
/// target.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, HostArguments)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LayoutCommand {
    pub command: String,
    #[serde(default)]
    #[argument(default)]
    pub arguments: CommandArgumentValue,
}

impl LayoutCommand {
    fn command(&self) -> Command {
        Command {
            name: self.command.clone().into(),
            arguments: self.arguments.clone(),
        }
    }
}

/// What a package sets on tabs besides their members.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TabsSpec {
    /// The key of the member to show, whichever showed before.
    pub selected: Option<String>,
    /// Runs when the user shows another member, whose key is the `choice` of
    /// its arguments.
    pub change: Option<LayoutCommand>,
}

/// A group of members the package describes, in order.
pub(crate) struct GroupSpec {
    pub arrangement: Arrangement,
    /// The widest the group is, centered in its place, in the units of
    /// `pixels`.
    pub max_width: Option<f32>,
    /// Arrows past the first or last row of a tree member of this column
    /// move to the tree member before or after it.
    pub continuous: bool,
    /// A line separates the members.
    pub dividers: bool,
    pub tabs: TabsSpec,
    pub members: Vec<MemberSpec>,
}

pub(crate) struct MemberSpec {
    /// The name that keeps the member's view when the package replaces the
    /// layout, unique in the layout. A member without one is always new.
    pub key: Option<String>,
    pub size: LayoutSize,
    /// Has focus when the composite opens; a group gives it to its first
    /// view. In tabs it also selects the member.
    pub focused: bool,
    /// The label of the member's tab, for a member of tabs.
    pub title: Option<String>,
    /// Runs when the user closes the member's tab, which has a close button
    /// only with it. The package takes the member out.
    pub close: Option<LayoutCommand>,
    /// The most lines an editor, or rows a tree, shows before
    /// it scrolls, when the layout is sized to its content.
    pub limit: Option<u32>,
    /// The name the user's dragged size is remembered under. A member sized
    /// in pixels shows a handle on the edge it shares with the member before
    /// it: the top one in a column, the left one in a row.
    pub resize: Option<String>,
    pub content: ContentSpec,
}

pub(crate) enum ContentSpec {
    /// An editor on `buffer`, which is the text of `document` when given and
    /// an extension buffer otherwise.
    Editor {
        buffer: Entity<Buffer>,
        document: Option<DocumentId>,
        /// Muted text shown while the buffer is empty.
        placeholder: Option<String>,
        /// The contributed view that holds the editor, whose settings scope
        /// it resolves in.
        view: Option<String>,
        /// Whether the editor draws as a text field: inset, in a rounded
        /// border that shows focus.
        frame: bool,
        /// Whether the editor shows the end of its text after each change.
        follow: bool,
    },
    /// A tree of the contributed view of this kind.
    Tree(String),
    /// A web view a package created, which a layout shows in one place.
    Web(Entity<WebView>),
    Connector(ConnectorSpec),
    /// A wrapping row of checkboxes and buttons.
    Controls {
        items: Vec<ControlItem>,
        align: RowAlign,
        /// Whether an item that does not fit moves to a new line.
        wrap: bool,
    },
    /// Space along the group's axis that draws nothing.
    Spacer,
    Group(GroupSpec),
}

impl ContentSpec {
    /// The views and rows of controls beneath the content.
    fn leaf_count(&self) -> usize {
        match self {
            Self::Group(group) => group.leaf_count(),
            Self::Connector(_) | Self::Spacer => 0,
            _ => 1,
        }
    }

    fn collect_documents(&self, documents: &mut Vec<DocumentId>) {
        match self {
            Self::Editor {
                document: Some(document),
                ..
            } if !documents.contains(document) => documents.push(*document),
            Self::Group(group) => group.collect_documents(documents),
            _ => {}
        }
    }

    fn collect_web_views(&self, views: &mut Vec<Entity<WebView>>) {
        match self {
            Self::Web(view) => views.push(view.clone()),
            Self::Group(group) => {
                for member in &group.members {
                    member.content.collect_web_views(views);
                }
            }
            _ => {}
        }
    }
}

impl GroupSpec {
    pub(crate) fn leaf_count(&self) -> usize {
        self.members
            .iter()
            .map(|member| member.content.leaf_count())
            .sum()
    }

    /// The documents the editors beneath the group show, each once.
    pub(crate) fn documents(&self) -> Vec<DocumentId> {
        let mut documents = Vec::new();
        self.collect_documents(&mut documents);
        documents
    }

    fn collect_documents(&self, documents: &mut Vec<DocumentId>) {
        for member in &self.members {
            member.content.collect_documents(documents);
        }
    }

    /// Whether a web view is beneath the group.
    pub(crate) fn has_web_views(&self) -> bool {
        let mut views = Vec::new();
        for member in &self.members {
            member.content.collect_web_views(&mut views);
        }
        !views.is_empty()
    }

    /// Whether a layout built from the group may show its web views: each
    /// appears once, and no layout shows it but `current`, the layout the
    /// group would replace.
    pub(crate) fn places_web_views(&self, current: Option<&Layout>, cx: &App) -> bool {
        let mut views = Vec::new();
        for member in &self.members {
            member.content.collect_web_views(&mut views);
        }
        let mut seen = std::collections::HashSet::new();
        views.iter().all(|view| {
            seen.insert(view.entity_id())
                && view.read(cx).placement().is_none_or(|placed| {
                    current.is_some_and(|layout| Rc::ptr_eq(&placed, &layout.placement))
                })
        })
    }

    /// Whether an editor member beneath the group has this key.
    pub(crate) fn has_editor_key(&self, key: &str) -> bool {
        self.members.iter().any(|member| match &member.content {
            ContentSpec::Group(group) => group.has_editor_key(key),
            ContentSpec::Editor { .. } => member.key.as_deref() == Some(key),
            _ => false,
        })
    }

    /// The layout-order index of the view that has focus on open, if the
    /// layout names one.
    fn focused_leaf(&self) -> Option<usize> {
        let mut before = 0;
        for member in &self.members {
            let count = member.content.leaf_count();
            if member.focused && count > 0 {
                return Some(before);
            }
            if let ContentSpec::Group(group) = &member.content
                && let Some(inner) = group.focused_leaf()
            {
                return Some(before + inner);
            }
            before += count;
        }
        None
    }
}

/// A view a composite lays out and can give focus to: a member's view, or a
/// row of controls.
#[derive(Clone)]
pub(crate) enum Leaf {
    Editor(Entity<EditorView>),
    Tree(Entity<TreeView>),
    Web(Entity<WebView>),
    Controls(Entity<ControlsView>),
}

impl Leaf {
    pub(crate) fn editor(&self) -> Option<&Entity<EditorView>> {
        match self {
            Self::Editor(view) => Some(view),
            _ => None,
        }
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Editor(view) => view.focus_handle(cx),
            Self::Tree(view) => view.focus_handle(cx),
            Self::Web(view) => view.focus_handle(cx),
            Self::Controls(view) => view.focus_handle(cx),
        }
    }

    /// Where the view stands in the layout's Tab order.
    fn focus_member(&self, cx: &App) -> FocusMember {
        match self {
            Self::Editor(view) => FocusMember::Editor {
                framed: view.read(cx).is_framed(),
            },
            Self::Tree(_) => FocusMember::Tree,
            Self::Web(_) => FocusMember::Web,
            Self::Controls(view) => FocusMember::Controls(view.read(cx).stops()),
        }
    }

    /// Call `changed` on the observing entity whenever the view notifies.
    #[allow(dead_code)]
    pub(crate) fn observe<T: 'static>(
        &self,
        cx: &mut Context<T>,
        mut changed: impl FnMut(&mut T, &mut Context<T>) + 'static,
    ) -> Subscription {
        match self {
            Self::Editor(view) => cx.observe(view, move |this, _, cx| changed(this, cx)),
            Self::Tree(view) => cx.observe(view, move |this, _, cx| changed(this, cx)),
            Self::Web(view) => cx.observe(view, move |this, _, cx| changed(this, cx)),
            Self::Controls(view) => cx.observe(view, move |this, _, cx| changed(this, cx)),
        }
    }

    pub(crate) fn entity_id(&self) -> EntityId {
        match self {
            Self::Editor(view) => view.entity_id(),
            Self::Tree(view) => view.entity_id(),
            Self::Web(view) => view.entity_id(),
            Self::Controls(view) => view.entity_id(),
        }
    }

    pub(crate) fn view_node(&self, cx: &App) -> ViewNode {
        match self {
            Self::Editor(view) => view.view_node(cx),
            Self::Tree(view) => view.view_node(cx),
            Self::Web(view) => view.view_node(cx),
            Self::Controls(view) => ViewNode::leaf(view.entity_id(), ViewKind::Controls),
        }
    }

    pub(crate) fn command_view(&self) -> CommandView {
        match self {
            Self::Editor(view) => CommandView::Editor(view.clone()),
            Self::Tree(view) => CommandView::Extension(ExtensionView::Tree(view.clone())),
            Self::Web(view) => CommandView::Web(view.clone()),
            Self::Controls(view) => CommandView::Controls(view.clone()),
        }
    }

    /// The height of the view's content, showing at most `limit` lines or
    /// rows.
    fn natural_height(&self, limit: usize, cx: &App) -> f32 {
        let lines = |view: &Entity<EditorView>| {
            let view = view.read(cx);
            let count = view.model().read(cx).line_count().min(limit);
            count as f32 * view.line_height() + view.frame_height(cx)
        };
        match self {
            Self::Editor(view) => lines(view),
            Self::Tree(view) => view.read(cx).natural_height(limit) * zoom::factor(cx),
            // A web view has no height of its own, and controls lay
            // themselves out.
            Self::Web(_) | Self::Controls(_) => 0.,
        }
    }

    fn element(&self) -> AnyElement {
        match self {
            Self::Editor(view) => view.clone().into_any_element(),
            Self::Tree(view) => view.clone().into_any_element(),
            Self::Web(view) => view.clone().into_any_element(),
            Self::Controls(view) => view.clone().into_any_element(),
        }
    }

    /// The web view this is, if it is one.
    pub(crate) fn web_view(&self) -> Option<&Entity<WebView>> {
        match self {
            Self::Web(view) => Some(view),
            _ => None,
        }
    }

    /// The contributed view this is, if it is one.
    fn hosted(&self) -> Option<ExtensionView> {
        match self {
            Self::Editor(_) | Self::Web(_) | Self::Controls(_) => None,
            Self::Tree(view) => Some(ExtensionView::Tree(view.clone())),
        }
    }
}

/// What a built member shows, which a layout update compares to decide
/// whether a view of the same key is still the right one.
#[derive(Clone, PartialEq)]
enum Source {
    Buffer(Entity<Buffer>),
    Tree(String),
    Web(EntityId),
    Connector,
    Controls,
    Spacer,
    Group,
}

impl Source {
    fn of(content: &ContentSpec) -> Self {
        match content {
            ContentSpec::Editor { buffer, .. } => Self::Buffer(buffer.clone()),
            ContentSpec::Tree(kind) => Self::Tree(kind.clone()),
            ContentSpec::Web(view) => Self::Web(view.entity_id()),
            ContentSpec::Connector(_) => Self::Connector,
            ContentSpec::Controls { .. } => Self::Controls,
            ContentSpec::Spacer => Self::Spacer,
            ContentSpec::Group(_) => Self::Group,
        }
    }
}

/// The instances of the contributed views among `leaves`.
fn hosted_ids(leaves: &[Leaf], cx: &App) -> Vec<ViewId> {
    leaves
        .iter()
        .filter_map(Leaf::hosted)
        .map(|view| view.instance_id(cx))
        .collect()
}

/// A member of a built group.
struct Member {
    key: Option<String>,
    source: Source,
    size: LayoutSize,
    title: Option<String>,
    close: Option<LayoutCommand>,
    /// The lines or rows the package limits the member's natural height to.
    limit: Option<u32>,
    resize: Option<String>,
    content: Content,
}

/// What dragging a resize handle starts from.
#[derive(Clone)]
struct ResizeDrag {
    name: String,
    /// Whether the member is in a row, so the drag sets its width.
    row: bool,
    /// The member's size as painted, in window pixels.
    start_size: Rc<Cell<Pixels>>,
    /// What a size is multiplied by to give window pixels.
    scale: f32,
    /// Where the pointer was along the group's axis when the drag began.
    origin: Rc<Cell<Option<Pixels>>>,
}

impl ResizeDrag {
    fn along(&self, position: Point<Pixels>) -> Pixels {
        if self.row { position.x } else { position.y }
    }
}

/// The drag's ghost, which shows nothing.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The handle on the leading edge of a member sized in pixels, which grows
/// the member as it is dragged away from it. `size` holds the member's painted
/// size once it is laid out.
fn resize_handle(
    name: &str,
    row: bool,
    size: Rc<Cell<Pixels>>,
    scale: f32,
    cx: &App,
) -> Stateful<Div> {
    let drag = ResizeDrag {
        name: name.to_owned(),
        row,
        start_size: size,
        scale,
        origin: Rc::new(Cell::new(None)),
    };
    let hover = theme(cx).paint_color(color::BORDER_HOVER);
    let thickness = px(design_system::chrome::MIN_RESIZE_HANDLE);
    let handle = div()
        .id(SharedString::from(format!("layout-resize-{name}")))
        .debug_selector({
            let name = name.to_owned();
            move || format!("layout-resize-{name}")
        })
        .absolute()
        .top_0()
        .left_0();
    let handle = if row {
        handle
            .left(-thickness / 2.)
            .h_full()
            .w(thickness)
            .cursor(CursorStyle::ResizeLeftRight)
    } else {
        handle
            .top(-thickness / 2.)
            .w_full()
            .h(thickness)
            .cursor(CursorStyle::ResizeUpDown)
    };
    handle
        // A press on the handle is not one on the views it overlaps.
        .block_mouse_except_scroll()
        .hover(move |style| style.bg(hover))
        .on_drag(drag, |drag, _, window, cx| {
            drag.origin.set(Some(drag.along(window.mouse_position())));
            cx.new(|_| NoGhost)
        })
        .on_drag_move::<ResizeDrag>(|event, window, cx| {
            let drag = event.drag(cx).clone();
            let Some(start) = drag.origin.get() else {
                return;
            };
            let dragged = start - drag.along(event.event.position);
            let size = f32::from(drag.start_size.get() + dragged) / drag.scale;
            let max = if drag.row {
                layout_sizes::MAX_WIDTH
            } else {
                layout_sizes::MAX_HEIGHT
            };
            layout_sizes::remember(&drag.name, size, max, cx);
            window.refresh();
        })
}

impl Member {
    /// The size of a member sized in pixels: the user's dragged size when it
    /// has a name for one, else `pixels` as the package gave it.
    fn pixels(&self, pixels: f32, cx: &App) -> f32 {
        self.resize
            .as_deref()
            .and_then(|name| layout_sizes::remembered(name, cx))
            .unwrap_or(pixels)
    }

    /// The natural height of the member's content.
    fn extent(&self, sizing: Sizing, cx: &App) -> Extent {
        match &self.content {
            Content::Leaf(leaf) => {
                Extent::Leaf(leaf.natural_height(natural_limit(self.limit, sizing), cx))
            }
            Content::Group(group) => group.read(cx).0.extent(cx),
            Content::Connector(_) | Content::Controls(_) | Content::Spacer => Extent::Leaf(0.),
        }
    }
}

/// The views of the layout being replaced, which the new one takes from: the
/// keyed views by key, and the rows of controls by position.
#[derive(Default)]
struct Kept {
    keyed: HashMap<String, (Source, Content)>,
    controls: VecDeque<Entity<ControlsView>>,
}

#[derive(Clone)]
enum Content {
    Leaf(Leaf),
    Group(Entity<GroupView>),
    Connector(Entity<ConnectorView>),
    Controls(Entity<ControlsView>),
    Spacer,
}

impl Content {
    /// The view that has focus on entering this content: the first, or the
    /// shown member of tabs.
    fn entry_leaf(&self, cx: &App) -> Option<Leaf> {
        match self {
            Self::Leaf(leaf) => Some(leaf.clone()),
            Self::Group(group) => {
                let group = &group.read(cx).0;
                match group.arrangement {
                    Arrangement::Tabs => group.members.get(group.active)?.content.entry_leaf(cx),
                    _ => group
                        .members
                        .iter()
                        .find_map(|member| member.content.entry_leaf(cx)),
                }
            }
            Self::Connector(_) | Self::Controls(_) | Self::Spacer => None,
        }
    }

    fn element(&self) -> AnyElement {
        match self {
            Self::Leaf(leaf) => leaf.element(),
            Self::Group(group) => group.clone().into_any_element(),
            Self::Connector(connector) => connector.clone().into_any_element(),
            Self::Controls(controls) => controls.clone().into_any_element(),
            Self::Spacer => div().into_any_element(),
        }
    }
}

/// A built group. A nested one is a view of its own, so it has an identity
/// in the view tree.
struct Group {
    sizing: Sizing,
    arrangement: Arrangement,
    /// The widest the group is, centered in its place.
    max_width: Option<f32>,
    continuous: bool,
    /// A line separates the members.
    dividers: bool,
    members: Vec<Member>,
    /// The member tabs show.
    active: usize,
    /// The package chose the member tabs show in the last layout.
    chosen: bool,
    /// Runs when the user shows another member of tabs.
    change: Option<LayoutCommand>,
    run: RunCommand,
    /// The scroll of a column whose members all keep their size.
    scroll: ScrollHandle,
    /// The tree and row the column last scrolled into view.
    revealed: Rc<RefCell<Option<(EntityId, String)>>>,
}

struct GroupView(Group);

impl Group {
    /// Build `spec` for the window `window`. A keyed member takes the view
    /// of the same key from `kept` when it shows the same thing. `shown` is
    /// the key of the member tabs showed before, which stays shown if it is
    /// still there.
    fn build(
        spec: GroupSpec,
        window: &str,
        sizing: Sizing,
        run: &RunCommand,
        kept: &mut Kept,
        shown: Option<&str>,
        cx: &mut App,
    ) -> Self {
        let mut active = None;
        let mut named = None;
        let TabsSpec { selected, change } = spec.tabs;
        let shown = selected.as_deref().or(shown);
        let members: Vec<Member> = spec
            .members
            .into_iter()
            .enumerate()
            .map(|(index, member)| {
                let source = Source::of(&member.content);
                let reused = member.key.as_ref().and_then(|key| {
                    if kept
                        .keyed
                        .get(key)
                        .is_some_and(|(found, _)| *found == source)
                    {
                        kept.keyed.remove(key).map(|(_, content)| content)
                    } else {
                        None
                    }
                });
                if member.focused && active.is_none() {
                    active = Some(index);
                }
                if member.key.as_deref().is_some_and(|key| Some(key) == shown) {
                    named = Some(index);
                }
                // An editor as tall as its text stops scrolling at its last line.
                let fits = sizing == Sizing::Natural || member.size == LayoutSize::Fit;
                let content = match (member.content, reused) {
                    (ContentSpec::Group(group), Some(Content::Group(entity))) => {
                        let before = entity.read(cx).0.shown_key();
                        entity.update(cx, |view, cx| {
                            let scroll = view.0.scroll.clone();
                            view.0 = Self::build(
                                group,
                                window,
                                sizing,
                                run,
                                kept,
                                before.as_deref(),
                                cx,
                            );
                            view.0.scroll = scroll;
                            cx.notify();
                        });
                        Content::Group(entity)
                    }
                    (
                        ContentSpec::Editor {
                            placeholder,
                            view: settings_view,
                            frame,
                            follow,
                            ..
                        },
                        Some(content),
                    ) => {
                        if let Content::Leaf(Leaf::Editor(view)) = &content {
                            view.update(cx, |view, cx| {
                                view.set_placeholder(placeholder, cx);
                                view.set_settings_view(settings_view, cx);
                                view.set_framed(frame, cx);
                                view.set_follow(follow);
                                view.set_fits_text(fits, cx);
                            });
                        }
                        content
                    }
                    (_, Some(content)) => content,
                    (
                        ContentSpec::Editor {
                            buffer,
                            placeholder,
                            view: settings_view,
                            frame,
                            follow,
                            ..
                        },
                        None,
                    ) => Content::Leaf(Leaf::Editor(cx.new(|cx| {
                        let mut view = EditorView::new(buffer, cx);
                        view.set_placeholder(placeholder, cx);
                        view.set_settings_view(settings_view, cx);
                        view.set_framed(frame, cx);
                        view.set_follow(follow);
                        view.set_fits_text(fits, cx);
                        view
                    }))),
                    (ContentSpec::Tree(kind), None) => Content::Leaf(Leaf::Tree(cx.new(|cx| {
                        TreeView::new(kind, window.to_owned(), cx).in_member(member.key.clone())
                    }))),
                    (ContentSpec::Web(view), None) => Content::Leaf(Leaf::Web(view)),
                    (ContentSpec::Connector(spec), None) => {
                        Content::Connector(cx.new(|_| ConnectorView::new(spec, run.clone())))
                    }
                    (ContentSpec::Controls { items, align, wrap }, _) => {
                        match kept.controls.pop_front() {
                            Some(view) => {
                                view.update(cx, |view, cx| view.set_items(items, align, wrap, cx));
                                Content::Controls(view)
                            }
                            None => {
                                Content::Controls(cx.new(|cx| {
                                    ControlsView::new(items, align, wrap, run.clone(), cx)
                                }))
                            }
                        }
                    }
                    (ContentSpec::Spacer, _) => Content::Spacer,
                    (ContentSpec::Group(group), None) => {
                        let group = Self::build(group, window, sizing, run, kept, None, cx);
                        Content::Group(cx.new(|_| GroupView(group)))
                    }
                };
                Member {
                    key: member.key,
                    source,
                    size: member.size,
                    title: member.title,
                    close: member.close,
                    limit: member.limit,
                    resize: member.resize,
                    content,
                }
            })
            .collect();
        Self {
            sizing,
            arrangement: spec.arrangement,
            max_width: spec.max_width,
            continuous: spec.continuous,
            dividers: spec.dividers,
            scroll: ScrollHandle::new(),
            revealed: Rc::default(),
            members,
            active: named.or(active).unwrap_or(0),
            chosen: selected.is_some(),
            change,
            run: run.clone(),
        }
    }

    /// The key of the member tabs show, if it has one.
    fn shown_key(&self) -> Option<String> {
        match self.arrangement {
            Arrangement::Tabs => self.members.get(self.active)?.key.clone(),
            _ => None,
        }
    }

    /// Move the keyed members and the rows of controls beneath this group
    /// into `kept`.
    fn keep(&self, kept: &mut Kept, cx: &App) {
        for member in &self.members {
            if let Some(key) = &member.key {
                kept.keyed
                    .insert(key.clone(), (member.source.clone(), member.content.clone()));
            }
            match &member.content {
                Content::Group(group) => group.read(cx).0.keep(kept, cx),
                Content::Controls(controls) => kept.controls.push_back(controls.clone()),
                _ => {}
            }
        }
    }

    /// The editor of the member keyed `key`, at any depth.
    fn keyed_editor(&self, key: &str, cx: &App) -> Option<Entity<EditorView>> {
        self.members
            .iter()
            .find_map(|member| match &member.content {
                Content::Leaf(Leaf::Editor(view)) if member.key.as_deref() == Some(key) => {
                    Some(view.clone())
                }
                Content::Group(group) => group.read(cx).0.keyed_editor(key, cx),
                _ => None,
            })
    }

    /// The connectors beneath this group.
    fn connectors(&self, cx: &App) -> Vec<Entity<ConnectorView>> {
        let mut connectors = Vec::new();
        for member in &self.members {
            match &member.content {
                Content::Connector(connector) => connectors.push(connector.clone()),
                Content::Group(group) => connectors.extend(group.read(cx).0.connectors(cx)),
                Content::Leaf(_) | Content::Controls(_) | Content::Spacer => {}
            }
        }
        connectors
    }

    /// The text of every label in the controls members, in layout order.
    #[cfg(any(test, feature = "test-support"))]
    fn control_labels(&self, cx: &App) -> Vec<String> {
        self.members
            .iter()
            .flat_map(|member| match &member.content {
                Content::Controls(controls) => controls.read(cx).labels(),
                Content::Group(group) => group.read(cx).0.control_labels(cx),
                Content::Leaf(_) | Content::Connector(_) | Content::Spacer => Vec::new(),
            })
            .collect()
    }

    /// Every button of the controls members, in layout order.
    #[cfg(any(test, feature = "test-support"))]
    fn control_buttons(&self, cx: &App) -> Vec<(String, bool)> {
        self.members
            .iter()
            .flat_map(|member| match &member.content {
                Content::Controls(controls) => controls.read(cx).buttons(),
                Content::Group(group) => group.read(cx).0.control_buttons(cx),
                Content::Leaf(_) | Content::Connector(_) | Content::Spacer => Vec::new(),
            })
            .collect()
    }

    /// The running control of every controls member, in layout order.
    #[cfg(test)]
    fn controls_running(&self, cx: &App) -> Vec<Option<usize>> {
        self.members
            .iter()
            .flat_map(|member| match &member.content {
                Content::Controls(controls) => vec![controls.read(cx).running()],
                Content::Group(group) => group.read(cx).0.controls_running(cx),
                Content::Leaf(_) | Content::Connector(_) | Content::Spacer => Vec::new(),
            })
            .collect()
    }

    /// Point each connector at the editors its keys name.
    fn connect(&self, cx: &mut App) {
        for connector in self.connectors(cx) {
            let editors = {
                let spec = &connector.read(cx).spec;
                self.keyed_editor(&spec.first, cx)
                    .zip(self.keyed_editor(&spec.second, cx))
            };
            connector.update(cx, |connector, cx| {
                connector.editors = editors.map(|(first, second)| [first, second]);
                cx.notify();
            });
        }
    }

    /// Show the members that lead to the view `focus`, so the tabs show it.
    /// Returns whether the view is beneath this group.
    fn reveal(&mut self, focus: EntityId, cx: &mut App) -> bool {
        for (index, member) in self.members.iter().enumerate() {
            let contains = match &member.content {
                Content::Leaf(leaf) => leaf.entity_id() == focus,
                Content::Controls(controls) => controls.entity_id() == focus,
                Content::Group(group) => group.update(cx, |view, cx| {
                    let found = view.0.reveal(focus, cx);
                    cx.notify();
                    found
                }),
                Content::Connector(_) | Content::Spacer => false,
            };
            if contains {
                if self.arrangement == Arrangement::Tabs {
                    self.active = index;
                }
                return true;
            }
        }
        false
    }

    /// The view to give focus instead of the view `focus`, when that is in a
    /// member of tabs other than the one the package chose to show.
    fn displaced(&self, focus: EntityId, cx: &App) -> Option<Leaf> {
        let (index, member) = self
            .members
            .iter()
            .enumerate()
            .find(|(_, member)| match &member.content {
                Content::Leaf(leaf) => leaf.entity_id() == focus,
                Content::Controls(controls) => controls.entity_id() == focus,
                Content::Group(group) => group
                    .read(cx)
                    .0
                    .leaves(cx)
                    .iter()
                    .any(|leaf| leaf.entity_id() == focus),
                Content::Connector(_) | Content::Spacer => false,
            })?;
        if self.chosen && index != self.active {
            return self.members[self.active].content.entry_leaf(cx);
        }
        match &member.content {
            Content::Group(group) => group.read(cx).0.displaced(focus, cx),
            _ => None,
        }
    }

    /// The index of the member that has focus or shows, for the group's node.
    fn shown(&self) -> usize {
        match self.arrangement {
            Arrangement::Tabs => self.active,
            _ => 0,
        }
    }

    /// The views and rows of controls beneath this group in layout order.
    fn leaves(&self, cx: &App) -> Vec<Leaf> {
        let mut leaves = Vec::new();
        for member in &self.members {
            match &member.content {
                Content::Leaf(leaf) => leaves.push(leaf.clone()),
                Content::Controls(controls) => leaves.push(Leaf::Controls(controls.clone())),
                Content::Group(group) => leaves.extend(group.read(cx).0.leaves(cx)),
                Content::Connector(_) | Content::Spacer => {}
            }
        }
        leaves
    }

    /// Add to `chains` the layout-order indices of the tree members of each
    /// continuous column beneath this group, this one included, whose views
    /// start at index `start`. Returns how many views are beneath it.
    fn tree_chains(&self, start: usize, chains: &mut Vec<Vec<usize>>, cx: &App) -> usize {
        let mut index = start;
        let mut chain = Vec::new();
        for member in &self.members {
            match &member.content {
                Content::Leaf(leaf) => {
                    if matches!(leaf, Leaf::Tree(_)) {
                        chain.push(index);
                    }
                    index += 1;
                }
                Content::Controls(_) => index += 1,
                Content::Group(group) => index += group.read(cx).0.tree_chains(index, chains, cx),
                Content::Connector(_) | Content::Spacer => {}
            }
        }
        if self.continuous {
            chains.push(chain);
        }
        index - start
    }

    /// Add to `tabs` each tabs group beneath this one with the layout-order
    /// range of its members' views, whose views start at index `start`.
    /// Returns how many views are beneath this group.
    fn tab_ranges(&self, start: usize, tabs: &mut Vec<TabRanges>, cx: &App) -> usize {
        let mut index = start;
        for member in &self.members {
            index += match &member.content {
                Content::Leaf(_) | Content::Controls(_) => 1,
                Content::Group(group) => {
                    let inner = &group.read(cx).0;
                    if inner.arrangement == Arrangement::Tabs {
                        let begin = index;
                        let mut ranges = Vec::new();
                        let mut at = index;
                        for tab in &inner.members {
                            let count = match &tab.content {
                                Content::Leaf(_) | Content::Controls(_) => 1,
                                Content::Group(nested) => {
                                    nested.read(cx).0.tab_ranges(at, tabs, cx)
                                }
                                Content::Connector(_) | Content::Spacer => 0,
                            };
                            ranges.push(at..at + count);
                            at += count;
                        }
                        tabs.push((group.clone(), ranges));
                        at - begin
                    } else {
                        inner.tab_ranges(index, tabs, cx)
                    }
                }
                Content::Connector(_) | Content::Spacer => 0,
            };
        }
        index - start
    }

    /// The nested groups beneath this one in layout order, this one's
    /// excluded.
    #[cfg(any(test, feature = "test-support"))]
    fn groups(&self, cx: &App) -> Vec<Entity<GroupView>> {
        let mut groups = Vec::new();
        for member in &self.members {
            if let Content::Group(group) = &member.content {
                groups.push(group.clone());
                groups.extend(group.read(cx).0.groups(cx));
            }
        }
        groups
    }

    /// The group's node of kind `kind`, whose focus is the member holding
    /// `focused`.
    fn node(&self, id: EntityId, kind: ViewKind, focused: EntityId, cx: &App) -> ViewNode {
        let children: Vec<ViewNode> = self
            .members
            .iter()
            .filter_map(|member| match &member.content {
                Content::Leaf(leaf) => Some(leaf.view_node(cx)),
                Content::Controls(controls) => {
                    Some(ViewNode::leaf(controls.entity_id(), ViewKind::Controls))
                }
                Content::Group(group) => Some(group.read(cx).0.node(
                    group.entity_id(),
                    ViewKind::Composite,
                    focused,
                    cx,
                )),
                Content::Connector(_) | Content::Spacer => None,
            })
            .collect();
        ViewNode {
            id,
            kind,
            editor: None,
            focus: Some(
                children
                    .iter()
                    .position(|child| child.path_to(focused).is_some())
                    .unwrap_or(self.shown()),
            ),
            children,
        }
    }

    /// The natural height of the group.
    fn extent(&self, cx: &App) -> Extent {
        let scale = self.scale(cx);
        let members = |sized: bool| {
            self.members
                .iter()
                .map(|member| match member.size {
                    LayoutSize::Pixels(pixels) if sized => {
                        Extent::Leaf(member.pixels(pixels, cx) * scale)
                    }
                    _ => member.extent(self.sizing, cx),
                })
                .collect()
        };
        match self.arrangement {
            Arrangement::Column => {
                let mut members: Vec<Extent> = members(true);
                let borders = members.len().saturating_sub(1) as f32 * self.divider();
                members.push(Extent::Leaf(borders));
                Extent::Sum(members)
            }
            Arrangement::Row => Extent::Max(members(false)),
            Arrangement::Tabs => Extent::Sum(vec![
                Extent::Leaf(design_system::tabs::STRIP_HEIGHT * zoom::factor(cx)),
                Extent::Max(members(false)),
            ]),
        }
    }

    /// The width of the line between members.
    fn divider(&self) -> f32 {
        if self.dividers { MEMBER_BORDER } else { 0. }
    }

    /// What a member's `pixels` are multiplied by.
    fn scale(&self, cx: &App) -> f32 {
        match self.sizing {
            Sizing::Fill => 1.,
            Sizing::Natural => zoom::factor(cx),
        }
    }

    /// A row or column of its members, centered in its place when it has a
    /// maximum width. A column whose members all keep their size scrolls as a
    /// whole when they don't fit, rather than shrinking them. In a row, a
    /// member the user can resize shrinks before it squeezes the others out.
    fn render(&self, cx: &App) -> Div {
        let scale = self.scale(cx);
        let border = theme(cx).paint_color(color::BORDER);
        let row = self.arrangement == Arrangement::Row;
        let bases: Vec<SlotBasis> = self
            .members
            .iter()
            .map(|member| {
                // A group lays itself out, controls included, which have no
                // natural height of their own.
                if !row
                    && member.size == LayoutSize::Fit
                    && matches!(member.content, Content::Group(_))
                {
                    return SlotBasis::Content;
                }
                slot_basis(
                    member.size,
                    row,
                    self.sizing,
                    |pixels| member.pixels(pixels, cx) * scale,
                    || member.extent(self.sizing, cx).height(),
                )
            })
            .collect();
        let scrolls = self.arrangement == Arrangement::Column
            && !bases
                .iter()
                .any(|basis| matches!(basis, SlotBasis::Grow(_)));
        let group = div().flex().min_w_0().min_h_0();
        let group = if scrolls {
            group.w_full()
        } else {
            group.size_full()
        };
        let yields = |member: &Member| {
            row && member.resize.is_some() && matches!(member.size, LayoutSize::Pixels(_))
        };
        let min_width = if self.members.iter().any(yields) {
            px(layout_sizes::MIN_SIZE * scale)
        } else {
            px(0.)
        };
        let mut group = if row {
            group.flex_row()
        } else {
            group.flex_col()
        };
        for (index, (member, basis)) in self.members.iter().zip(bases).enumerate() {
            let mut slot = div().min_w_0().min_h_0().flex_shrink(1.);
            match basis {
                SlotBasis::Grow(weight) => {
                    slot = slot.flex_basis(px(0.)).min_w(min_width);
                    slot.style().flex_grow = Some(weight);
                }
                // The border between members is inside the slot.
                SlotBasis::Natural(height) => {
                    let border = if index > 0 { self.divider() } else { 0. };
                    slot = if scrolls {
                        slot.flex_none().h(px(height + border))
                    } else {
                        slot.flex_basis(px(height + border))
                    };
                }
                SlotBasis::Content => slot = slot.flex_none(),
                SlotBasis::Fixed(pixels) => {
                    slot = if yields(member) {
                        slot.w(px(pixels)).min_w(min_width)
                    } else if row {
                        slot.flex_none().w(px(pixels))
                    } else {
                        slot.flex_none().h(px(pixels))
                    };
                }
            }
            if let Some(key) = &member.key {
                let key = key.clone();
                slot = slot.debug_selector(move || format!("layout-member-{key}"));
            }
            if index > 0 && self.dividers {
                slot = if row {
                    slot.border_l_1()
                } else {
                    slot.border_t_1()
                }
                .border_color(border);
            }
            let mut slot = slot.relative();
            let mut handle = None;
            if let (Some(name), LayoutSize::Pixels(_)) = (&member.resize, member.size)
                && index > 0
            {
                let size = Rc::new(Cell::new(Pixels::ZERO));
                handle = Some(resize_handle(name, row, size.clone(), scale, cx));
                // The slot's border is outside its content.
                let border = px(self.divider());
                slot = slot.on_children_prepainted(move |bounds, _, _| {
                    let content = bounds[0].size;
                    size.set(border + if row { content.width } else { content.height });
                });
            }
            group = group.child(
                slot.child(div().size_full().child(member.content.element()))
                    .children(handle),
            );
        }
        let group = match self.max_width {
            Some(width) => div()
                .flex()
                .flex_row()
                .justify_center()
                .w_full()
                .min_w_0()
                .min_h_0()
                .when(!scrolls, |centered| centered.size_full())
                .child(group.max_w(px(width * scale))),
            None => group,
        };
        if !scrolls {
            return group;
        }
        let trees: Vec<Entity<TreeView>> = self
            .leaves(cx)
            .into_iter()
            .filter_map(|leaf| match leaf {
                Leaf::Tree(tree) => Some(tree),
                _ => None,
            })
            .collect();
        let scroll = self.scroll.clone();
        let revealed = self.revealed.clone();
        div().size_full().min_h_0().child(
            div()
                .on_children_prepainted(move |_, window, cx| {
                    reveal_selection(&trees, &scroll, &revealed, window, cx);
                })
                .id("layout-column-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(group),
        )
    }
}

/// Scroll a column so the selected row of its focused tree shows, once each
/// time that tree or row changes, so the column scrolls freely otherwise.
fn reveal_selection(
    trees: &[Entity<TreeView>],
    scroll: &ScrollHandle,
    revealed: &RefCell<Option<(EntityId, String)>>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((tree, row, bounds)) = trees.iter().find_map(|tree| {
        let view = tree.read(cx);
        if !view.focus_handle(cx).contains_focused(window, cx) {
            return None;
        }
        let (row, bounds) = view.selected_row_bounds()?;
        Some((tree.entity_id(), row, bounds))
    }) else {
        return;
    };
    let key = (tree, row);
    if revealed.borrow().as_ref() == Some(&key) {
        return;
    }
    *revealed.borrow_mut() = Some(key);
    let viewport = scroll.bounds();
    let offset = scroll.offset();
    let shift = if bounds.top() < viewport.top() {
        viewport.top() - bounds.top()
    } else if bounds.bottom() > viewport.bottom() {
        viewport.bottom() - bounds.bottom()
    } else {
        return;
    };
    scroll.set_offset(point(offset.x, offset.y + shift));
    // This frame is already laid out, so the view drawing the column draws
    // again with the new scroll.
    cx.notify(window.current_view());
}

/// The strip between two editors, with a band joining each link's lines on
/// one side to its lines on the other, and the buttons of the band under the
/// pointer.
struct ConnectorView {
    spec: ConnectorSpec,
    /// The editors the spec's keys name, when the layout has them.
    editors: Option<[Entity<EditorView>; 2]>,
    run: RunCommand,
    /// The strip's bounds as of its last paint.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The link whose buttons show.
    hovered: Option<usize>,
    /// The button pressed and not yet released, by link and action, and
    /// where the press was.
    pressed: Option<(usize, usize, Point<Pixels>)>,
}

/// The corners of the band that joins the vertical span `first` on the left
/// edge `x0` to the span `second` on the right edge `x1`, or nothing when
/// both spans lie wholly above or below `visible`.
pub(crate) fn band(
    first: (Pixels, Pixels),
    second: (Pixels, Pixels),
    (x0, x1): (Pixels, Pixels),
    visible: (Pixels, Pixels),
) -> Option<[Point<Pixels>; 4]> {
    if (first.1 < visible.0 && second.1 < visible.0)
        || (first.0 > visible.1 && second.0 > visible.1)
    {
        return None;
    }
    Some([
        point(x0, first.0),
        point(x1, second.0),
        point(x1, second.1),
        point(x0, first.1),
    ])
}

/// The hit area of a link's button in the strip between `x0` and `x1`,
/// around the button as drawn: at
/// `edge`, for the link's span on that edge, or in the middle of the strip
/// for the middle of both spans when the button is the link's only one. It
/// sits at the span's top, or centered on it when the span has no lines, so a
/// pure insertion or removal keeps a full-size target at its boundary.
pub(crate) fn action_bounds(
    spans: ((Pixels, Pixels), (Pixels, Pixels)),
    edge: Option<ConnectorEdge>,
    (x0, x1): (Pixels, Pixels),
) -> Bounds<Pixels> {
    use design_system::connector::{BUTTON_SIZE, HIT_SIZE, INSET};
    let (left, span) = match edge {
        Some(ConnectorEdge::First) => (x0 + px(INSET), spans.0),
        Some(ConnectorEdge::Second) => (x1 - px(INSET + BUTTON_SIZE), spans.1),
        None => (
            (x0 + x1 - px(BUTTON_SIZE)) / 2.,
            ((spans.0.0 + spans.1.0) / 2., (spans.0.1 + spans.1.1) / 2.),
        ),
    };
    let top = if span.0 == span.1 {
        span.0 - px(BUTTON_SIZE / 2.)
    } else {
        span.0
    };
    Bounds::new(point(left, top), size(px(BUTTON_SIZE), px(BUTTON_SIZE)))
        .dilate(px((HIT_SIZE - BUTTON_SIZE) / 2.))
}

/// A link as the strip lays it out: the index of its link, its band, and
/// the bounds of each of its buttons that shows whole, by action index.
#[derive(Debug)]
pub(crate) struct LinkShape {
    pub link: usize,
    pub corners: [Point<Pixels>; 4],
    pub buttons: Vec<(usize, Bounds<Pixels>)>,
}

/// Whether `at` is inside the band of `corners`, between its edges.
fn in_band(corners: &[Point<Pixels>; 4], at: Point<Pixels>) -> bool {
    let (x0, x1) = (corners[0].x, corners[1].x);
    if at.x < x0 || at.x >= x1 || x1 <= x0 {
        return false;
    }
    let t = (at.x - x0) / (x1 - x0);
    let top = corners[0].y + (corners[1].y - corners[0].y) * t;
    let bottom = corners[3].y + (corners[2].y - corners[3].y) * t;
    top <= at.y && at.y < bottom
}

/// The link whose buttons show with the pointer at `at`: the one whose band
/// it is over, else the one whose button it is over.
pub(crate) fn hovered_link(shapes: &[LinkShape], at: Point<Pixels>) -> Option<usize> {
    shapes
        .iter()
        .find(|shape| in_band(&shape.corners, at))
        .or_else(|| {
            shapes
                .iter()
                .find(|shape| shape.buttons.iter().any(|(_, bounds)| bounds.contains(&at)))
        })
        .map(|shape| shape.link)
}

impl ConnectorView {
    fn new(spec: ConnectorSpec, run: RunCommand) -> Self {
        Self {
            spec,
            editors: None,
            run,
            bounds: Rc::default(),
            hovered: None,
            pressed: None,
        }
    }

    /// The links to paint between the edges `x`, following both editors'
    /// scrolling as of their last paint. Buttons show only whole inside the
    /// editors' text.
    fn shapes(&self, x: (Pixels, Pixels), cx: &App) -> Vec<LinkShape> {
        let Some([first, second]) = &self.editors else {
            return Vec::new();
        };
        let (first, second) = (first.read(cx), second.read(cx));
        let text = first.text_bounds();
        let visible = (text.top(), text.bottom());
        let span = |view: &EditorView, lines: &Range<u32>| {
            (
                view.line_top(lines.start as usize, cx),
                view.line_top(lines.end as usize, cx),
            )
        };
        self.spec
            .links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let spans = (span(first, &link.first), span(second, &link.second));
                let corners = band(spans.0, spans.1, x, visible)?;
                let buttons = link
                    .actions
                    .iter()
                    .enumerate()
                    .map(|(action, spec)| {
                        let edge = (link.actions.len() > 1).then_some(spec.edge);
                        (action, action_bounds(spans, edge, x))
                    })
                    .filter(|(_, bounds)| bounds.top() >= visible.0 && bounds.bottom() <= visible.1)
                    .collect();
                Some(LinkShape {
                    link: index,
                    corners,
                    buttons,
                })
            })
            .collect()
    }

    /// The link whose buttons show with the pointer at `at`.
    fn link_at(&self, at: Point<Pixels>, cx: &App) -> Option<usize> {
        let bounds = self.bounds.get();
        if !bounds.contains(&at) {
            return None;
        }
        hovered_link(&self.shapes((bounds.left(), bounds.right()), cx), at)
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A drag that starts on a button does not click it.
        if let Some((_, _, at)) = self.pressed
            && {
                let moved = event.position - at;
                f32::from(moved.x).hypot(f32::from(moved.y)) > design_system::connector::CLICK_SLOP
            }
        {
            self.pressed = None;
        }
        if self.link_at(event.position, cx) != self.hovered {
            cx.notify();
        }
    }

    /// Run the action pressed, when the release is on that same button.
    fn release(&mut self, link: usize, action: usize, window: &Window, cx: &mut Context<Self>) {
        if self
            .pressed
            .take()
            .is_none_or(|(pressed, index, _)| (pressed, index) != (link, action))
        {
            return;
        }
        let Some(spec) = self
            .spec
            .links
            .get(link)
            .and_then(|link| link.actions.get(action))
        else {
            return;
        };
        let command = Command {
            name: spec.command.as_str().into(),
            arguments: spec.arguments.clone(),
        };
        let (run, handle) = (self.run.clone(), window.window_handle());
        cx.defer(move |cx| {
            run.run(handle, command, cx);
        });
    }

    fn button(
        &self,
        link: usize,
        action: usize,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use design_system::connector::{BUTTON_SIZE, ICON_SIZE};
        let spec = self.spec.links.get(link)?.actions.get(action)?;
        let theme = theme(cx);
        let origin = self.bounds.get().origin;
        let hover = theme.paint_color(color::BUTTON_HOVER_BACKGROUND);
        let face = div()
            .size(px(BUTTON_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(design_system::radius::SM))
            .text_size(px(ICON_SIZE))
            .text_color(theme.paint_color(color::TEXT))
            .bg(theme.paint_color(color::BUTTON_BACKGROUND))
            .group_hover("connector-action", move |style| style.bg(hover))
            .child(AppIcon::new(ref_definition(&spec.icon, false, cx)));
        // The hit area is larger than the button it surrounds.
        Some(
            div()
                .id(("connector-action", action))
                .group("connector-action")
                .debug_selector(move || format!("connector-action-{link}-{action}"))
                .absolute()
                .left(bounds.left() - origin.x)
                .top(bounds.top() - origin.y)
                .size(bounds.size.width)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(face)
                .tooltip(tooltip(spec.label.clone()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.pressed = Some((link, action, event.position));
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseUpEvent, window, cx| {
                        this.release(link, action, window, cx);
                    }),
                )
                .into_any_element(),
        )
    }
}

impl Render for ConnectorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.bounds.get();
        let shapes = self.shapes((bounds.left(), bounds.right()), cx);
        let mouse = window.mouse_position();
        self.hovered = bounds
            .contains(&mouse)
            .then(|| hovered_link(&shapes, mouse))
            .flatten();
        let buttons: Vec<AnyElement> = shapes
            .iter()
            .filter(|shape| Some(shape.link) == self.hovered)
            .flat_map(|shape| {
                shape
                    .buttons
                    .iter()
                    .filter_map(|(action, bounds)| self.button(shape.link, *action, *bounds, cx))
                    .collect::<Vec<_>>()
            })
            .collect();
        let view = cx.entity();
        let painted = self.bounds.clone();
        let bands = canvas(
            move |bounds, _, _| painted.set(bounds),
            move |bounds, (), window, cx| {
                let view = view.read(cx);
                let Some([first, _]) = &view.editors else {
                    return;
                };
                let text = first.read(cx).text_bounds();
                let mask = Bounds {
                    origin: point(bounds.origin.x, text.origin.y),
                    size: size(bounds.size.width, text.size.height),
                };
                let shapes = view.shapes((bounds.left(), bounds.right()), cx);
                let theme = theme(cx);
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    for shape in shapes {
                        let Some(link) = view.spec.links.get(shape.link) else {
                            continue;
                        };
                        let mut path = PathBuilder::fill();
                        path.move_to(shape.corners[0]);
                        for corner in &shape.corners[1..] {
                            path.line_to(*corner);
                        }
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, theme.paint_color(link.color.as_str()));
                        }
                    }
                });
            },
        )
        .size_full();
        div()
            .id("connector")
            .relative()
            .size_full()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.mouse_move(event, cx);
            }))
            .on_hover(cx.listener(|_, _: &bool, _, cx| cx.notify()))
            // A scroll that starts on a button does not click it.
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| {
                this.pressed = None;
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.pressed = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| this.pressed = None),
            )
            .child(bands)
            .children(buttons)
    }
}

impl GroupView {
    /// Show the `index`th member of tabs and return the handle of the view
    /// to give focus.
    fn select(&mut self, index: usize, cx: &mut Context<Self>) -> Option<FocusHandle> {
        let member = self.0.members.get(index)?;
        let handle = member
            .content
            .entry_leaf(cx)
            .map(|leaf| leaf.focus_handle(cx));
        self.0.active = index;
        cx.notify();
        handle
    }

    /// The command that tells the package the user shows the `index`th
    /// member, unless it shows already.
    fn change_to(&self, index: usize) -> Option<Command> {
        if index == self.0.active {
            return None;
        }
        let key = self.0.members.get(index)?.key.clone()?;
        let mut command = self.0.change.as_ref()?.command();
        command.arguments = with_choice(&command.arguments, key);
        Some(command)
    }

    /// The button that closes the `index`th tab, for a tab that can be closed.
    fn close_button(&self, index: usize, cx: &App) -> Option<Stateful<Div>> {
        let close = self.0.members[index].close.as_ref()?.command();
        let run = self.0.run.clone();
        let hover = theme(cx).paint_color(color::BUTTON_HOVER_BACKGROUND);
        Some(
            div()
                .id(("composite-tab-close", index))
                .debug_selector(move || format!("composite-tab-close-{index}"))
                .size(zoom::rems(design_system::tabs::CLOSE_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(zoom::rems(design_system::radius::SM))
                .hover(move |style| style.bg(hover))
                .child("×")
                .on_click(move |_, window, cx| {
                    // The click is not one on the tab.
                    cx.stop_propagation();
                    run.run(window.window_handle(), close.clone(), cx);
                }),
        )
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx);
        let entity = cx.entity();
        let strip = div()
            .flex()
            .flex_row()
            .flex_none()
            .h(zoom::rems(design_system::tabs::STRIP_HEIGHT))
            .items_end()
            .bg(theme.paint_color(color::TAB_BAR_BACKGROUND))
            .border_b_1()
            .border_color(theme.paint_color(color::BORDER))
            .children(self.0.members.iter().enumerate().map(|(index, member)| {
                let active = index == self.0.active;
                let entity = entity.clone();
                let run = self.0.run.clone();
                let close = member
                    .close
                    .as_ref()
                    .map(|close| (close.command(), run.clone()));
                div()
                    .id(("composite-tab", index))
                    .debug_selector(move || format!("composite-tab-{index}"))
                    .px(zoom::rems(design_system::tabs::PADDING_X))
                    .py(zoom::rems(design_system::tabs::PADDING_Y))
                    .text_size(zoom::rems(design_system::tabs::TEXT_SIZE))
                    .flex()
                    .items_center()
                    .gap(zoom::rems(design_system::tabs::GAP))
                    .cursor_pointer()
                    .border_b_2()
                    .when(active, |tab| {
                        tab.bg(theme.paint_color(color::TAB_ACTIVE_BACKGROUND))
                            .text_color(theme.paint_color(color::TAB_ACTIVE_FOREGROUND))
                            .border_color(theme.paint_color(color::TAB_ACCENT))
                    })
                    .when(!active, |tab| {
                        tab.border_color(transparent_black())
                            .text_color(theme.paint_color(color::TAB_INACTIVE_FOREGROUND))
                            .hover(|style| {
                                style.bg(theme.paint_color(color::LIST_HOVER_BACKGROUND))
                            })
                    })
                    .child(member.title.clone().unwrap_or_default())
                    .children(self.close_button(index, cx))
                    .when_some(close, |tab, (close, run)| {
                        tab.on_mouse_up(MouseButton::Middle, move |_, window, cx| {
                            run.run(window.window_handle(), close.clone(), cx);
                        })
                    })
                    .on_click(move |_, window, cx| {
                        let (change, handle) = entity.update(cx, |group, cx| {
                            (group.change_to(index), group.select(index, cx))
                        });
                        if let Some(handle) = handle {
                            window.focus(&handle, cx);
                        }
                        if let Some(change) = change {
                            run.run(window.window_handle(), change, cx);
                        }
                    })
            }));
        let shown = self.0.members.get(self.0.active).map(|member| {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(div().size_full().child(member.content.element()))
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(strip)
            .children(shown)
    }
}

impl Render for GroupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.0.arrangement {
            Arrangement::Tabs => self.render_tabs(cx),
            Arrangement::Row | Arrangement::Column => self.0.render(cx),
        }
    }
}

/// The views of a composite and which one commands act on.
pub(crate) struct Shared {
    leaves: RefCell<Rc<[Leaf]>>,
    focused: Cell<usize>,
    /// The layout-order indices of the trees of each continuous column.
    chains: RefCell<Vec<Vec<usize>>>,
    /// Each tabs group and the layout-order ranges of its members' views.
    tabs: RefCell<Vec<TabRanges>>,
}

/// A tabs group and the layout-order range of each member's views.
type TabRanges = (Entity<GroupView>, Vec<Range<usize>>);

impl Shared {
    pub(crate) fn leaves(&self) -> Rc<[Leaf]> {
        self.leaves.borrow().clone()
    }

    pub(crate) fn focused_leaf(&self) -> Leaf {
        self.leaves.borrow()[self.focused.get()].clone()
    }

    /// Give focus to the nearest tree before the focused one, or after it
    /// when `forward`, in their continuous column, selecting that tree's
    /// last or first row and clearing the selection of the tree it leaves.
    /// Trees with no row to select are passed over.
    /// Returns whether a tree took focus.
    pub(crate) fn step_tree(&self, forward: bool, cx: &mut App) -> bool {
        let candidates = chain_steps(&self.chains.borrow(), self.focused.get(), forward);
        let leaves = self.leaves();
        let found = candidates.into_iter().find(|index| match &leaves[*index] {
            Leaf::Tree(tree) => tree.update(cx, |tree, cx| tree.select_edge(!forward, cx)),
            _ => false,
        });
        let Some(index) = found else {
            return false;
        };
        // Only the tree with focus shows a selection.
        if let Leaf::Tree(left) = &leaves[self.focused.replace(index)] {
            left.update(cx, |tree, cx| tree.clear_selection(cx));
        }
        true
    }
}

impl Shared {
    /// Where focus is: the focused view, or the focused item of the focused
    /// row of controls.
    fn focus_stop(&self, cx: &App) -> FocusStop {
        let member = self.focused.get();
        match &self.leaves.borrow()[member] {
            Leaf::Controls(view) => FocusStop {
                member,
                item: view.read(cx).selected(),
            },
            _ => FocusStop::member(member),
        }
    }

    /// Move focus to the next focus stop, or the previous one unless
    /// `forward`, wrapping. Returns whether focus moved.
    pub(crate) fn step_focus(&self, forward: bool, cx: &mut App) -> bool {
        let leaves = self.leaves();
        let mut members: Vec<FocusMember> =
            leaves.iter().map(|leaf| leaf.focus_member(cx)).collect();
        for (group, ranges) in self.tabs.borrow().iter() {
            let shown = group.read(cx).0.active;
            for (index, range) in ranges.iter().enumerate() {
                if index != shown {
                    members[range.clone()].fill(FocusMember::Hidden);
                }
            }
        }
        let from = self.focus_stop(cx);
        let Some(to) = step_focus(&members, from, forward) else {
            return false;
        };
        if to == from {
            return false;
        }
        focus_stop(&leaves, to, cx);
        self.focused.set(to.member);
        true
    }
}

/// Select the item of a row of controls that `stop` names.
fn focus_stop(leaves: &[Leaf], stop: FocusStop, cx: &mut App) {
    if let Some(Leaf::Controls(view)) = leaves.get(stop.member) {
        view.update(cx, |view, cx| view.select(stop.item, cx));
    }
}

/// Where focus goes in a layout of `leaves` when it opens, which marks the
/// view at `focused` focused, if any.
fn initial_stop(leaves: &[Leaf], focused: Option<usize>, cx: &App) -> FocusStop {
    let members: Vec<FocusMember> = leaves.iter().map(|leaf| leaf.focus_member(cx)).collect();
    let control = leaves
        .iter()
        .enumerate()
        .find_map(|(member, leaf)| match leaf {
            Leaf::Controls(view) => view
                .read(cx)
                .marked_focused()
                .map(|item| FocusStop { member, item }),
            _ => None,
        });
    initial_focus(&members, focused, control)
}

/// The view among `leaves` to give focus instead of the `index`th, which the
/// member of tabs that the package chose to show hides.
fn shown_instead(root: &Group, leaves: &[Leaf], index: usize, cx: &App) -> Option<usize> {
    let leaf = root.displaced(leaves[index].entity_id(), cx)?;
    leaves
        .iter()
        .position(|other| other.entity_id() == leaf.entity_id())
}

/// The trees an arrow leaving the tree at `focused` may move to, nearest
/// first: those before it in its continuous column, or after it when
/// `forward`.
fn chain_steps(chains: &[Vec<usize>], focused: usize, forward: bool) -> Vec<usize> {
    let Some((chain, position)) = chains.iter().find_map(|chain| {
        let position = chain.iter().position(|index| *index == focused)?;
        Some((chain, position))
    }) else {
        return Vec::new();
    };
    if forward {
        chain[position + 1..].to_vec()
    } else {
        chain[..position].iter().rev().copied().collect()
    }
}

/// What replacing a layout did beyond the views themselves.
pub(crate) struct LayoutChange {
    /// The contributed views the new layout added, which the host binds.
    pub attached: Vec<ExtensionView>,
    /// The focused view was removed, so another has focus.
    pub focus_moved: bool,
}

/// A built layout: its groups and views, and which view commands act on.
pub(crate) struct Layout {
    root: Group,
    /// Runs the command of a clicked control.
    run: RunCommand,
    /// The views in layout order, which the layout holds at least one of, and
    /// the index of the one that has focus or had it last.
    shared: Rc<Shared>,
    /// The instances of the contributed views, which the host unbinds when
    /// the layout is released.
    hosted: Vec<ViewId>,
    /// Watches each view's focus; set up on the first render after the layout
    /// changes, which has the window.
    focus_subscriptions: Vec<Subscription>,
    /// The token the layout's web views hold while it shows them, so it lives
    /// exactly as long as the layout.
    placement: Rc<()>,
}

impl Layout {
    /// A layout of `spec` in the window `window`; the spec is a row or column that holds at
    /// least one view.
    pub(crate) fn new(
        spec: GroupSpec,
        window: &str,
        sizing: Sizing,
        run: RunCommand,
        cx: &mut App,
    ) -> Self {
        debug_assert!(spec.leaf_count() > 0 && spec.arrangement != Arrangement::Tabs);
        let marked = spec.focused_leaf();
        let mut root = Group::build(spec, window, sizing, &run, &mut Kept::default(), None, cx);
        root.connect(cx);
        let leaves: Rc<[Leaf]> = root.leaves(cx).into();
        let stop = initial_stop(&leaves, marked, cx);
        focus_stop(&leaves, stop, cx);
        let focused = shown_instead(&root, &leaves, stop.member, cx).unwrap_or(stop.member);
        root.reveal(leaves[focused].entity_id(), cx);
        let hosted = hosted_ids(&leaves, cx);
        let placement = Rc::new(());
        place_web_views(&leaves, &placement, cx);
        let mut chains = Vec::new();
        root.tree_chains(0, &mut chains, cx);
        let mut tabs = Vec::new();
        root.tab_ranges(0, &mut tabs, cx);
        Self {
            root,
            run,
            shared: Rc::new(Shared {
                leaves: RefCell::new(leaves),
                focused: Cell::new(focused),
                chains: RefCell::new(chains),
                tabs: RefCell::new(tabs),
            }),
            hosted,
            focus_subscriptions: Vec::new(),
            placement,
        }
    }

    /// Replace the layout with `spec`, which like the first is a row or
    /// column that holds at least one view. A keyed member keeps its view
    /// when it shows the same thing, and so keeps the view's handle, state,
    /// and focus. When the focused view goes, the layout's own initial focus
    /// takes over.
    pub(crate) fn update(
        &mut self,
        spec: GroupSpec,
        window: &str,
        sizing: Sizing,
        cx: &mut App,
    ) -> LayoutChange {
        debug_assert!(spec.leaf_count() > 0 && spec.arrangement != Arrangement::Tabs);
        let before = self.shared.leaves();
        let focused = self.shared.focused_leaf().entity_id();
        let marked = spec.focused_leaf();
        let mut kept = Kept::default();
        self.root.keep(&mut kept, cx);
        self.root = Group::build(spec, window, sizing, &self.run, &mut kept, None, cx);
        self.root.connect(cx);
        let leaves: Rc<[Leaf]> = self.root.leaves(cx).into();
        let kept_focus = leaves.iter().position(|leaf| leaf.entity_id() == focused);
        let index = kept_focus.unwrap_or_else(|| {
            let stop = initial_stop(&leaves, marked, cx);
            focus_stop(&leaves, stop, cx);
            stop.member
        });
        let displaced = shown_instead(&self.root, &leaves, index, cx);
        let index = displaced.unwrap_or(index);
        self.root.reveal(leaves[index].entity_id(), cx);
        let new = |leaf: &&Leaf| !before.iter().any(|old| old.entity_id() == leaf.entity_id());
        let attached = leaves.iter().filter(new).filter_map(Leaf::hosted).collect();
        let gone: Vec<ViewId> = before
            .iter()
            .filter(|old| {
                !leaves
                    .iter()
                    .any(|leaf| leaf.entity_id() == old.entity_id())
            })
            .filter_map(Leaf::hosted)
            .map(|view| view.instance_id(cx))
            .collect();
        for view in before
            .iter()
            .filter(|old| {
                !leaves
                    .iter()
                    .any(|leaf| leaf.entity_id() == old.entity_id())
            })
            .filter_map(Leaf::web_view)
        {
            view.update(cx, |view, _| view.unplace(&self.placement));
        }
        place_web_views(&leaves, &self.placement, cx);
        self.hosted = hosted_ids(&leaves, cx);
        let mut chains = Vec::new();
        self.root.tree_chains(0, &mut chains, cx);
        *self.shared.chains.borrow_mut() = chains;
        let mut tabs = Vec::new();
        self.root.tab_ranges(0, &mut tabs, cx);
        *self.shared.tabs.borrow_mut() = tabs;
        *self.shared.leaves.borrow_mut() = leaves;
        self.shared.focused.set(index);
        self.focus_subscriptions.clear();
        detach_views(gone, cx);
        LayoutChange {
            attached,
            focus_moved: kept_focus.is_none() || displaced.is_some(),
        }
    }

    /// The instances of the contributed views, to unbind when the layout is
    /// released.
    pub(crate) fn take_hosted(&mut self) -> Vec<ViewId> {
        std::mem::take(&mut self.hosted)
    }

    /// The contributed views the layout holds, which the host binds.
    pub(crate) fn hosted_views(&self) -> Vec<ExtensionView> {
        self.shared
            .leaves()
            .iter()
            .filter_map(Leaf::hosted)
            .collect()
    }

    /// The editor of the member keyed `key`, at any depth.
    pub(crate) fn keyed_editor(&self, key: &str, cx: &App) -> Option<Entity<EditorView>> {
        self.root.keyed_editor(key, cx)
    }

    /// The views in layout order.
    pub(crate) fn leaves(&self) -> Rc<[Leaf]> {
        self.shared.leaves()
    }

    /// The focus handle of the view commands act on.
    pub(crate) fn focused_handle(&self, cx: &App) -> FocusHandle {
        self.shared.focused_leaf().focus_handle(cx)
    }

    /// Treat the `index`th view as the one with focus, as its gaining focus
    /// does; whether that changed which view has it.
    pub(crate) fn set_focused_leaf(&self, index: usize) -> bool {
        self.shared.focused.replace(index) != index
    }

    pub(crate) fn shared(&self) -> Rc<Shared> {
        self.shared.clone()
    }

    /// Track which view has focus, once for the current views. `layout`
    /// finds this layout in its owner and `moved` runs when focus moved to a
    /// different view of it.
    pub(crate) fn watch_focus<T: 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<T>,
        layout: impl Fn(&T) -> &Layout + Clone + 'static,
        moved: impl Fn(&mut T, &mut Context<T>) + Clone + 'static,
    ) {
        if !self.focus_subscriptions.is_empty() {
            return;
        }
        for leaf in self.shared.leaves().iter() {
            let handle = leaf.focus_handle(cx);
            let id = leaf.entity_id();
            let (layout, moved) = (layout.clone(), moved.clone());
            self.focus_subscriptions
                .push(cx.on_focus_in(&handle, window, move |this, _, cx| {
                    let layout = layout(this);
                    let index = layout
                        .shared
                        .leaves()
                        .iter()
                        .position(|leaf| leaf.entity_id() == id);
                    if let Some(index) = index
                        && layout.set_focused_leaf(index)
                    {
                        moved(this, cx);
                    }
                }));
        }
    }

    /// Whether a view of the layout has focus, as of `window`.
    pub(crate) fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.shared
            .leaves()
            .iter()
            .any(|leaf| leaf.focus_handle(cx).contains_focused(window, cx))
    }

    /// The root's node of kind `kind` with identity `id`, whose focus is the
    /// member holding the view commands act on.
    pub(crate) fn node(&self, id: EntityId, kind: ViewKind, cx: &App) -> ViewNode {
        self.root
            .node(id, kind, self.shared.focused_leaf().entity_id(), cx)
    }

    /// The height of the layout's content, in window pixels.
    pub(crate) fn natural_height(&self, cx: &App) -> f32 {
        self.root.extent(cx).height()
    }

    /// The root group as an element.
    pub(crate) fn render(&self, cx: &App) -> Div {
        self.root.render(cx)
    }

    /// The links of every connector, in layout order, as the lines of each
    /// side and the color key.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn connector_links(&self, cx: &App) -> Vec<(Range<u32>, Range<u32>, String)> {
        self.root
            .connectors(cx)
            .iter()
            .flat_map(|connector| {
                connector
                    .read(cx)
                    .spec
                    .links
                    .iter()
                    .map(|link| (link.first.clone(), link.second.clone(), link.color.clone()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The text of every label in the controls members, in layout order.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn control_labels(&self, cx: &App) -> Vec<String> {
        self.root.control_labels(cx)
    }

    /// The titles of the first tabs group and the index of the member it shows.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn tabs(&self, cx: &App) -> Option<(Vec<String>, usize)> {
        self.root.groups(cx).iter().find_map(|group| {
            let group = &group.read(cx).0;
            let titles = group.members.iter().filter_map(|tab| tab.title.clone());
            (group.arrangement == Arrangement::Tabs).then(|| (titles.collect(), group.active))
        })
    }

    /// Every button's label and whether it is disabled, in layout order.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn control_buttons(&self, cx: &App) -> Vec<(String, bool)> {
        self.root.control_buttons(cx)
    }

    /// The running control of every controls member, in layout order.
    #[cfg(test)]
    pub(crate) fn controls_running(&self, cx: &App) -> Vec<Option<usize>> {
        self.root.controls_running(cx)
    }

    /// The editors each connector joins, in layout order.
    #[cfg(test)]
    pub(crate) fn connected_editors(&self, cx: &App) -> Vec<Option<[EntityId; 2]>> {
        self.root
            .connectors(cx)
            .iter()
            .map(|connector| {
                connector
                    .read(cx)
                    .editors
                    .as_ref()
                    .map(|editors| editors.each_ref().map(Entity::entity_id))
            })
            .collect()
    }

    /// The links of the first connector as it last laid them out.
    #[cfg(test)]
    pub(crate) fn connector_shapes(&self, cx: &App) -> Vec<LinkShape> {
        let connectors = self.root.connectors(cx);
        let Some(connector) = connectors.first() else {
            return Vec::new();
        };
        let connector = connector.read(cx);
        let bounds = connector.bounds.get();
        connector.shapes((bounds.left(), bounds.right()), cx)
    }

    /// Show the `index`th tab of the tabs group `group` and return the handle
    /// of the view to give focus.
    #[cfg(test)]
    pub(crate) fn select_tab(
        &self,
        group: usize,
        index: usize,
        cx: &mut App,
    ) -> Option<FocusHandle> {
        let groups = self.root.groups(cx);
        groups
            .get(group)?
            .update(cx, |group, cx| group.select(index, cx))
    }
}

/// Record that the layout holding `placement` shows the web views among
/// `leaves`.
fn place_web_views(leaves: &[Leaf], placement: &Rc<()>, cx: &mut App) {
    for view in leaves.iter().filter_map(Leaf::web_view) {
        view.update(cx, |view, _| view.place(placement));
    }
}

/// Unbind contributed views the foreground no longer shows, once it is free.
pub(crate) fn detach_views(views: Vec<ViewId>, cx: &mut App) {
    if views.is_empty() {
        return;
    }
    cx.defer(move |cx| {
        for view in views {
            crate::app::extensions::host::detach_view_instance(view, cx);
        }
    });
}

/// The look of one toolbar button: a square that grows for a text face, drawn
/// pressed when `toggled`, dimmed when `disabled`, and highlighted when
/// `focused`. Callers add the content, tooltip, and click handler.
pub(crate) fn toolbar_button_face(
    button: Stateful<Div>,
    toggled: bool,
    disabled: bool,
    focused: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = theme(cx);
    let hover = theme.paint_color(color::BUTTON_HOVER_BACKGROUND);
    let selected = theme.paint_color(color::LIST_SELECTED_BACKGROUND);
    button
        .h(zoom::rems(design_system::toolbar::BUTTON_SIZE))
        .min_w(zoom::rems(design_system::toolbar::BUTTON_SIZE))
        .px(zoom::rems(design_system::toolbar::BUTTON_PADDING))
        .flex()
        .items_center()
        .justify_center()
        .rounded(zoom::rems(design_system::toolbar::BUTTON_RADIUS))
        .text_size(zoom::rems(design_system::toolbar::BUTTON_TEXT_SIZE))
        .text_color(theme.paint_color(color::TEXT))
        .when(toggled, |button| button.bg(selected))
        .when(focused, |button| button.bg(selected))
        .when(disabled, |button| {
            button.opacity(design_system::opacity::DISABLED)
        })
        .when(!disabled, |button| {
            button.cursor_pointer().hover(|style| style.bg(hover))
        })
}

/// Recompute, once the frame that asked has been drawn, which commands the
/// toolbar of `owner` shows disabled, and repaint it when they changed. A
/// toolbar cannot ask while it renders: its target reads the view being
/// rendered. `slot` is where `owner` keeps them.
pub(crate) fn refresh_unavailable<T: 'static>(
    owner: WeakEntity<T>,
    slot: fn(&mut T) -> &mut BTreeSet<String>,
    compute: impl FnOnce(&mut App) -> BTreeSet<String> + 'static,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        let fresh = compute(cx);
        let _ = owner.update(cx, |this, cx| {
            let slot = slot(this);
            if *slot != fresh {
                *slot = fresh;
                cx.notify();
            }
        });
    });
}

/// The items of a toolbar: buttons, badges, and spacers. A click runs `run`
/// with the window it was in and the button's command, once the foreground is
/// free, and the button's index. `shown` holds the IDs of the views shown in
/// the window, for buttons toggled by a view. `name` prefixes the element IDs
/// and test selectors. The button at `running` shows a spinner and ignores clicks, and
/// the others are disabled, as are those whose command is in `unavailable`.
pub(crate) fn toolbar_items(
    buttons: &[ToolbarButton],
    name: &'static str,
    running: Option<usize>,
    unavailable: &BTreeSet<String>,
    shown: &BTreeSet<String>,
    run: impl Fn(AnyWindowHandle, usize, Command, &mut App) + Clone + 'static,
    cx: &App,
) -> Vec<Stateful<Div>> {
    let theme = theme(cx);
    buttons
        .iter()
        .enumerate()
        .map(|(index, button)| {
            if button.spacer {
                return div().id((name, index)).flex_1();
            }
            if let Some(badge) = &button.badge {
                let tint = theme.paint_color(&badge.color);
                return div()
                    .id((name, index))
                    .debug_selector(move || format!("{name}-{index}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(zoom::rems(design_system::toolbar::BADGE_HEIGHT))
                    .w(zoom::rems(design_system::toolbar::BADGE_WIDTH))
                    .px(zoom::rems(design_system::toolbar::BADGE_PADDING))
                    .mr(zoom::rems(design_system::toolbar::GAP))
                    .rounded_full()
                    .text_size(zoom::rems(design_system::toolbar::BADGE_TEXT_SIZE))
                    .font_weight(design_system::pill::WEIGHT)
                    .bg(tint.opacity(design_system::opacity::TINT))
                    .text_color(tint)
                    .child(SharedString::from(badge.text.clone()));
            }
            let command = Command {
                name: button.command.as_str().into(),
                arguments: button.arguments.clone(),
            };
            let run = run.clone();
            let started = running == Some(index);
            let disabled = button.disabled
                || unavailable.contains(&button.command)
                || (running.is_some() && !started);
            toolbar_button_face(
                div()
                    .id((name, index))
                    .debug_selector(move || format!("{name}-{index}")),
                button.toggled.pressed(shown),
                disabled,
                false,
                cx,
            )
            .when(!disabled && !started, |button| {
                button.on_click(move |_, window, cx| {
                    let handle = window.window_handle();
                    let (run, command) = (run.clone(), command.clone());
                    cx.defer(move |cx| {
                        run(handle, index, command, cx);
                    });
                })
            })
            .when(started, |face| face.child(Spinner))
            .when(!started, |face| {
                face.children(
                    button
                        .icon
                        .as_ref()
                        .map(|icon| AppIcon::new(ref_definition(icon, false, cx))),
                )
            })
            .tooltip(tooltip(button.label.clone()))
        })
        .collect()
}

/// The bar of buttons above a layout, when it has any.
pub(crate) fn toolbar(
    buttons: &[ToolbarButton],
    name: &'static str,
    running: Option<usize>,
    unavailable: &BTreeSet<String>,
    run: impl Fn(AnyWindowHandle, usize, Command, &mut App) + Clone + 'static,
    cx: &App,
) -> Option<Stateful<Div>> {
    if buttons.is_empty() {
        return None;
    }
    let theme = theme(cx);
    Some(
        div()
            .id(name)
            .flex()
            .flex_row()
            .flex_none()
            .h(zoom::rems(design_system::toolbar::HEIGHT))
            .items_center()
            .gap(zoom::rems(design_system::toolbar::GAP))
            .px(zoom::rems(design_system::toolbar::EDGE_PADDING))
            .bg(theme.paint_color(color::EDITOR_BAR_BACKGROUND))
            .border_b_1()
            .border_color(theme.paint_color(color::BORDER))
            .children(toolbar_items(
                buttons,
                name,
                running,
                unavailable,
                &BTreeSet::new(),
                run,
                cx,
            )),
    )
}

#[cfg(test)]
mod tests {
    use super::{LayoutSize, Sizing, SlotBasis, chain_steps, natural_limit, slot_basis};

    fn basis(size: LayoutSize, row: bool, sizing: Sizing) -> SlotBasis {
        slot_basis(size, row, sizing, |pixels| pixels * 2., || 90.)
    }

    #[test]
    fn a_fit_member_of_a_column_takes_its_natural_height_however_the_layout_is_sized() {
        for sizing in [Sizing::Fill, Sizing::Natural] {
            assert_eq!(
                basis(LayoutSize::Fit, false, sizing),
                SlotBasis::Natural(90.)
            );
        }
    }

    #[test]
    fn a_weighted_member_of_a_column_grows_only_where_the_layout_fills_its_place() {
        let weight = LayoutSize::Weight(3.);
        assert_eq!(basis(weight, false, Sizing::Fill), SlotBasis::Grow(3.));
        assert_eq!(
            basis(weight, false, Sizing::Natural),
            SlotBasis::Natural(90.)
        );
        assert_eq!(basis(weight, true, Sizing::Natural), SlotBasis::Grow(3.));
    }

    #[test]
    fn pixel_and_auto_members_keep_their_size() {
        assert_eq!(
            basis(LayoutSize::Pixels(40.), false, Sizing::Fill),
            SlotBasis::Fixed(80.)
        );
        assert_eq!(
            basis(LayoutSize::Auto, false, Sizing::Fill),
            SlotBasis::Content
        );
    }

    #[test]
    fn a_layout_that_fills_its_place_counts_every_line_of_a_member_without_a_limit() {
        assert_eq!(natural_limit(None, Sizing::Fill), usize::MAX);
        assert_eq!(natural_limit(None, Sizing::Natural), 12);
        assert_eq!(natural_limit(Some(3), Sizing::Fill), 3);
        assert_eq!(natural_limit(Some(3), Sizing::Natural), 3);
    }

    #[test]
    fn an_arrow_leaving_a_tree_moves_through_the_trees_of_its_continuous_column() {
        let chains = [vec![0, 2, 5], vec![3, 4]];
        assert_eq!(chain_steps(&chains, 2, true), [5]);
        assert_eq!(chain_steps(&chains, 5, false), [2, 0]);
        assert!(chain_steps(&chains, 0, false).is_empty());
        assert!(chain_steps(&chains, 5, true).is_empty());
        assert_eq!(chain_steps(&chains, 3, true), [4]);
        // A tree outside any continuous column keeps the arrow.
        assert!(chain_steps(&chains, 1, true).is_empty());
    }
}
