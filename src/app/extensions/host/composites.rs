//! Composite view kinds that packages register and the instances they open.
//!
//! A kind is unique across packages and belongs to the lifecycle that
//! registered it. Each instance is a center tab the same lifecycle owns: it
//! closes when the instance is disposed, its kind is unregistered, or the
//! lifecycle ends.

use crate::app::editor::{PopoverContentSpec, ZoneContentSpec};
use gpui::{App, Context};
use knot_protocol::{
    BufferHandle, DocumentDestination, ExtensionKey, PresentationTarget, ViewContentKind,
    arguments::{
        ArgumentValue, Count, NamedTypes, ValueReader, check_not_empty, decode_field,
        decode_field_or_default, expect_record,
    },
    declarations::{DecodeError, HostArguments},
};
use std::collections::HashSet;
use std::num::NonZeroU32;

use super::ProductExtensionHost;
use super::handlers::{AccessError, OpenError, UpdateCompositeArguments};
use crate::app::composite_view::{CompositeTab, ScrollLink};
use crate::app::extensions::semantics::SemanticError;
use crate::app::product;
use crate::app::view_controls::{ControlItem, RowAlign, is_object_or_null};
use crate::app::view_layout::{
    Arrangement, CONNECTOR_WIDTH, ConnectorSpec, ContentSpec, GroupSpec, LayoutCommand, LayoutSize,
    MemberSpec, TabsSpec, ToolbarButton,
};
use knot_model::editor::popovers::{PopoverSpec, PopoverWidth};
use knot_model::editor::zones::ZoneSpec;

/// What `openComposite` opens: an instance of a registered kind.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompositeOpening {
    pub kind: String,
    pub tab: CompositeTabSpec,
    pub layout: LayoutWire,
    pub preview: bool,
    pub beside: bool,
    /// Move focus to the opened tab.
    pub focus: bool,
}

/// What an instance shows on its tab and in its toolbar.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CompositeTabSpec {
    pub title: String,
    pub icon: Option<knot_protocol::IconRef>,
    pub resource: Option<String>,
    pub tooltip: Option<String>,
    pub toolbar: Vec<ToolbarButton>,
    pub link: Option<ScrollLink>,
}

impl CompositeTabSpec {
    fn tab(self) -> Result<CompositeTab, OpenError> {
        Ok(CompositeTab {
            title: self.title,
            icon: self.icon,
            resource: self
                .resource
                .map(|uri| {
                    crate::app::resource::ResourceUri::parse(&uri)
                        .map_err(|_| OpenError::InvalidUri)
                })
                .transpose()?,
            tooltip: self.tooltip,
            toolbar: self.toolbar,
            link: self.link,
        })
    }
}

/// What a layout is for, which decides what it may hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Surface {
    Tab,
    Popover,
    Modal,
}

/// What the members of a layout checked so far name.
#[derive(Default)]
struct Seen {
    keys: HashSet<String>,
    editors: HashSet<String>,
    connectors: Vec<(String, String)>,
}

/// One member of a layout as the package sends it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayoutWire {
    /// Names the member across layout updates.
    key: Option<String>,
    size: Option<SizeWire>,
    focused: bool,
    /// The label of a member of tabs.
    title: Option<String>,
    /// What closing the tab of a member of tabs runs.
    close: Option<LayoutCommand>,
    /// Names the size the user drags a pixel-sized member to.
    resize: Option<String>,
    /// The widest a row or column is, centered in its place.
    max_width: Option<f32>,
    /// How arrows move between the trees of a column.
    navigation: Option<NavigationWire>,
    /// Whether a line separates the members of a row or column.
    dividers: Option<bool>,
    content: ContentWire,
}

#[derive(Clone, Copy, Debug, PartialEq, HostArguments)]
enum NavigationWire {
    /// Past a tree's first or last row, arrows move to the tree member
    /// before or after it.
    Continuous,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(tag = "type")]
enum ContentWire {
    /// An editor on a buffer of `buffers.create` or on a document, by
    /// identity.
    Editor {
        buffer: Option<u64>,
        document: Option<String>,
        max_lines: Option<NonZeroU32>,
        /// Muted text shown while the buffer is empty.
        placeholder: Option<String>,
        /// Whether the editor draws as a text field.
        #[argument(default)]
        frame: bool,
        /// Whether the editor shows the end of its text after each change.
        #[argument(default)]
        follow: bool,
    },
    /// A tree of the embedded view of this ID.
    Tree {
        view: String,
        max_rows: Option<NonZeroU32>,
    },
    /// A web view of `web.create`, by identity.
    Web {
        view: u64,
    },
    /// A strip that joins lines of two editors of the layout.
    Connector(ConnectorSpec),
    /// A row of labels, checkboxes, and buttons.
    Controls {
        items: Vec<ControlItem>,
        #[argument(default)]
        align: RowAlign,
        /// Whether an item that does not fit moves to a new line.
        #[argument(default = true)]
        wrap: bool,
    },
    /// Space along the group's axis that draws nothing.
    Spacer,
    Row {
        children: Vec<LayoutWire>,
    },
    Column {
        children: Vec<LayoutWire>,
    },
    Tabs {
        children: Vec<LayoutWire>,
        /// The key of the member to show.
        selected: Option<String>,
        /// What the user showing another member runs.
        change: Option<LayoutCommand>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SizeWire {
    Weight(f32),
    Pixels(f32),
    /// As tall as the member's content, in a column.
    Fit,
}

impl ArgumentValue for SizeWire {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if reader.text().as_deref() == Some("fit") {
            return Ok(Self::Fit);
        }
        let fields = if reader.is_record() {
            (
                decode_field(reader, "weight")?,
                decode_field(reader, "pixels")?,
            )
        } else {
            (None, None)
        };
        match fields {
            (Some(weight), None) => Ok(Self::Weight(weight)),
            (None, Some(pixels)) => Ok(Self::Pixels(pixels)),
            _ => Err(DecodeError::invalid(
                r#"must be "fit", { weight } or { pixels }"#,
            )),
        }
    }

    fn typescript(_: &mut NamedTypes) -> String {
        r#""fit" | { weight: number } | { pixels: number }"#.into()
    }
}

/// The fields that only some types of a member have. They are errors on the
/// others, where an author would expect them to do something.
const FIELDS_OF_TYPES: [(&str, &str); 7] = [
    ("maxLines", "editor"),
    ("placeholder", "editor"),
    ("frame", "editor"),
    ("follow", "editor"),
    ("maxRows", "tree"),
    ("selected", "tabs"),
    ("change", "tabs"),
];

impl ArgumentValue for LayoutWire {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        let kind: String = decode_field(reader, "type")?;
        for (field, owner) in FIELDS_OF_TYPES {
            if kind != owner {
                reader.enter_field(field)?;
                if !reader.is_undefined() {
                    let problem = format!(r#"is only for a member of type "{owner}""#);
                    return Err(DecodeError::invalid(problem).within(field));
                }
                reader.leave();
            }
        }
        Ok(Self {
            key: decode_field(reader, "key")?,
            size: decode_field(reader, "size")?,
            focused: decode_field_or_default(reader, "focused")?,
            title: decode_field(reader, "title")?,
            close: decode_field(reader, "close")?,
            resize: decode_field(reader, "resize")?,
            max_width: decode_field(reader, "maxWidth")?,
            navigation: decode_field(reader, "navigation")?,
            dividers: decode_field(reader, "dividers")?,
            content: ContentWire::decode(reader)?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        types.declare_nested("LayoutWire", |types| {
            let optional = "| null | undefined";
            format!(
                "{{ key?: string {optional}; size?: {size} {optional}; focused?: boolean {optional}; title?: string {optional}; close?: {close} {optional}; resize?: string {optional}; maxWidth?: number {optional}; navigation?: {navigation} {optional}; dividers?: boolean {optional} }} & ({content})",
                size = SizeWire::typescript(types),
                close = <LayoutCommand as ArgumentValue>::typescript(types),
                navigation = NavigationWire::typescript(types),
                content = ContentWire::typescript(types),
            )
        })
    }
}

impl LayoutWire {
    fn children(&self) -> Option<(Arrangement, &[LayoutWire])> {
        match &self.content {
            ContentWire::Row { children } => Some((Arrangement::Row, children)),
            ContentWire::Column { children } => Some((Arrangement::Column, children)),
            ContentWire::Tabs { children, .. } => Some((Arrangement::Tabs, children)),
            _ => None,
        }
    }

    /// Whether the member is or holds a web view.
    pub(crate) fn has_web_view(&self) -> bool {
        matches!(self.content, ContentWire::Web { .. })
            || self
                .children()
                .is_some_and(|(_, children)| children.iter().any(Self::has_web_view))
    }

    /// Checks the rules between the members of a layout for `surface`. A tab's
    /// layout holds a view; a popover's or modal's may hold none, and a
    /// popover's no controls either, leaving only its toolbar.
    pub(crate) fn check(&self, surface: Surface) -> Result<(), DecodeError> {
        let mut seen = Seen::default();
        let views = self.check_member(None, surface, &mut seen)?;
        for (first, second) in &seen.connectors {
            if first == second || !seen.editors.contains(first) || !seen.editors.contains(second) {
                return Err(DecodeError::invalid(
                    "has a connector that does not join two of its editors by key",
                ));
            }
        }
        if views == 0 && surface == Surface::Tab {
            return Err(DecodeError::invalid("needs a view"));
        }
        Ok(())
    }

    /// Checks one member, inside a group of `parent` unless it is the root, and
    /// returns how many views it holds.
    fn check_member(
        &self,
        parent: Option<Arrangement>,
        surface: Surface,
        seen: &mut Seen,
    ) -> Result<usize, DecodeError> {
        let invalid = |problem: &str| Err(DecodeError::invalid(problem));
        let wrong = |field: &str, problem: &str| Err(DecodeError::invalid(problem).within(field));
        let group = self.children();
        let arrangement = group.map(|(arrangement, _)| arrangement);
        let in_tabs = parent == Some(Arrangement::Tabs);

        if parent.is_none()
            && (self.focused
                || !matches!(arrangement, Some(Arrangement::Row | Arrangement::Column)))
        {
            return invalid("must be a row or column without focus");
        }
        if let Some(key) = &self.key {
            check_not_empty("key", key)?;
            if !seen.keys.insert(key.clone()) {
                return wrong("key", "must be unique in the layout");
            }
        }
        match self.size {
            Some(SizeWire::Weight(value) | SizeWire::Pixels(value))
                if !value.is_finite() || value <= 0. =>
            {
                return wrong("size", "must be positive");
            }
            Some(SizeWire::Fit) if parent.is_some_and(|parent| parent != Arrangement::Column) => {
                return wrong("size", r#"can be "fit" only in a column"#);
            }
            _ => {}
        }
        if let Some(name) = &self.resize {
            check_not_empty("resize", name)?;
            if !matches!(self.size, Some(SizeWire::Pixels(_))) {
                return wrong("resize", "requires a size in pixels");
            }
        }
        let is_line = matches!(arrangement, Some(Arrangement::Row | Arrangement::Column));
        if let Some(width) = self.max_width {
            if !is_line {
                return wrong("maxWidth", "is only for a row or column");
            }
            if !width.is_finite() || width <= 0. {
                return wrong("maxWidth", "must be positive");
            }
        }
        if self.navigation.is_some() && arrangement != Some(Arrangement::Column) {
            return wrong("navigation", "is only for a column");
        }
        if self.dividers.is_some() && !is_line {
            return wrong("dividers", "is only for a row or column");
        }
        match (in_tabs, &self.title) {
            (true, None) => return wrong("title", "is required for a member of tabs"),
            (false, Some(_)) => return wrong("title", "is only for a member of tabs"),
            _ => {}
        }
        if !in_tabs && self.close.is_some() {
            return wrong("close", "is only for a member of tabs");
        }

        let has_place = self.key.is_some() || self.focused || in_tabs;
        match &self.content {
            ContentWire::Editor {
                buffer,
                document,
                max_lines,
                ..
            } => {
                if buffer.is_some() == document.is_some() {
                    return invalid("must show either a buffer or a document");
                }
                if max_lines.is_some() && surface == Surface::Tab {
                    return wrong("maxLines", "is only for a popover, zone or modal");
                }
                seen.editors.extend(self.key.clone());
            }
            ContentWire::Tree { max_rows, .. } => {
                if max_rows.is_some() && surface == Surface::Tab {
                    return wrong("maxRows", "is only for a popover, zone or modal");
                }
            }
            ContentWire::Web { .. } => {
                if surface != Surface::Tab {
                    return invalid("must not be a web view in a popover, zone or modal");
                }
            }
            ContentWire::Connector(connector) => {
                if has_place {
                    return invalid("is a connector, which has no key or focus and is not in tabs");
                }
                seen.connectors
                    .push((connector.first.clone(), connector.second.clone()));
                return Ok(0);
            }
            ContentWire::Controls { .. } => {
                if has_place || self.size.is_some() || surface == Surface::Popover {
                    return invalid(
                        "is a controls member, which has no key, size or focus and is not in tabs, popovers or zones",
                    );
                }
                return Ok(0);
            }
            ContentWire::Spacer => {
                if has_place || self.size == Some(SizeWire::Fit) || surface == Surface::Popover {
                    return invalid(
                        "is a spacer, which has no key or focus, does not fit, and is not in tabs, popovers or zones",
                    );
                }
                return Ok(0);
            }
            ContentWire::Tabs {
                children,
                selected,
                change,
            } => {
                if selected.is_some() && !children.iter().any(|child| child.key == *selected) {
                    return wrong("selected", "must be the key of a member");
                }
                if let Some(change) = change {
                    if children.iter().any(|child| child.key.is_none()) {
                        return wrong("change", "requires a key on every member");
                    }
                    if !is_object_or_null(&change.arguments) {
                        return wrong("change.arguments", "must be an object");
                    }
                }
            }
            ContentWire::Row { .. } | ContentWire::Column { .. } => {}
        }
        let Some((arrangement, children)) = group else {
            return Ok(1);
        };
        if children.iter().filter(|child| child.focused).count() > 1 {
            return wrong("children", "must have at most one focused member");
        }
        let mut views = 0;
        for (index, child) in children.iter().enumerate() {
            views += child
                .check_member(Some(arrangement), surface, seen)
                .map_err(|error| error.within(&format!("children[{index}]")))?;
        }
        Ok(views)
    }

    /// The spec of a checked layout, with each leaf's content from `leaf`.
    fn spec<E>(
        &self,
        leaf: &mut impl FnMut(&ContentWire) -> Result<ContentSpec, E>,
    ) -> Result<MemberSpec, E> {
        let content = match self.children() {
            Some((arrangement, children)) => ContentSpec::Group(GroupSpec {
                arrangement,
                max_width: self.max_width,
                continuous: self.navigation == Some(NavigationWire::Continuous),
                dividers: self.dividers.unwrap_or(true),
                tabs: match &self.content {
                    ContentWire::Tabs {
                        selected, change, ..
                    } => TabsSpec {
                        selected: selected.clone(),
                        change: change.clone(),
                    },
                    _ => TabsSpec::default(),
                },
                members: children
                    .iter()
                    .map(|child| child.spec(leaf))
                    .collect::<Result<_, _>>()?,
            }),
            None => leaf(&self.content)?,
        };
        let size = match (self.size, &self.content) {
            (Some(SizeWire::Weight(weight)), _) => LayoutSize::Weight(weight),
            (Some(SizeWire::Pixels(pixels)), _) => LayoutSize::Pixels(pixels),
            (Some(SizeWire::Fit), _) => LayoutSize::Fit,
            (None, ContentWire::Connector(_)) => LayoutSize::Pixels(CONNECTOR_WIDTH),
            (None, ContentWire::Controls { .. }) => LayoutSize::Auto,
            (None, _) => LayoutSize::default(),
        };
        Ok(MemberSpec {
            key: self.key.clone(),
            size,
            focused: self.focused,
            title: self.title.clone(),
            close: self.close.clone(),
            resize: self.resize.clone(),
            limit: match self.content {
                ContentWire::Editor { max_lines, .. } => max_lines,
                ContentWire::Tree { max_rows, .. } => max_rows,
                _ => None,
            }
            .map(NonZeroU32::get),
            content,
        })
    }
}

/// What `openPopover` shows, and where.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = PopoverOptions::check)]
pub(crate) struct PopoverOptions {
    /// The lines of the editor's buffer the popover is anchored to.
    anchor: std::ops::Range<u32>,
    /// The view ID whose settings the layout's editors resolve in.
    view: Option<String>,
    #[argument(default)]
    width: PopoverWidth,
    #[argument(default)]
    focus: bool,
    #[argument(default)]
    toolbar: Vec<ToolbarButton>,
    layout: LayoutWire,
}

impl PopoverOptions {
    fn check(&self) -> Result<(), DecodeError> {
        if self.anchor.is_empty() {
            return Err(DecodeError::invalid("must span at least one line").within("anchor"));
        }
        check_embedded(self.view.as_ref(), &self.layout)
    }
}

/// What `openZone` shows, and where.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = ZoneOptions::check)]
pub(crate) struct ZoneOptions {
    /// The line the zone sits above.
    line: Count,
    /// The view ID whose settings the layout's editors resolve in.
    view: Option<String>,
    #[argument(default)]
    focus: bool,
    gutter: Option<String>,
    #[argument(default)]
    toolbar: Vec<ToolbarButton>,
    layout: LayoutWire,
}

impl ZoneOptions {
    fn check(&self) -> Result<(), DecodeError> {
        if let Some(gutter) = &self.gutter {
            check_not_empty("gutter", gutter)?;
        }
        check_embedded(self.view.as_ref(), &self.layout)
    }
}

/// Checks what popovers and zones have in common.
fn check_embedded(view: Option<&String>, layout: &LayoutWire) -> Result<(), DecodeError> {
    if let Some(view) = view {
        check_not_empty("view", view)?;
    }
    layout
        .check(Surface::Popover)
        .map_err(|error| error.within("layout"))
}

pub(super) struct OwnedComposite {
    kind: String,
    /// The target the instance opened with, which names it to its owner.
    target: PresentationTarget,
    /// Its identity, which stays the same when its tab moves to another pane.
    composite: knot_model::workbench::CompositeViewId,
    /// What its last update left on its tab, which the next one changes.
    tab: CompositeTabSpec,
}

impl OwnedComposite {
    /// Where the instance's tab is now, or `None` once it is closed.
    fn current_target(&self, cx: &App) -> Option<PresentationTarget> {
        product::operations::composite_target(&self.target, self.composite, cx)
    }
}

impl ProductExtensionHost {
    pub(crate) fn register_composite_kind(
        &mut self,
        owner: ExtensionKey,
        kind: String,
    ) -> Result<(), SemanticError> {
        if kind.is_empty() || kind.starts_with("knot.") || kind.chars().any(char::is_whitespace) {
            return Err(SemanticError::InvalidViewId);
        }
        if self.composite_kinds.contains_key(&kind) {
            return Err(SemanticError::ViewIdInUse);
        }
        self.composite_kinds.insert(kind, owner);
        Ok(())
    }

    /// Remove a kind of the owner and close its instances.
    pub(crate) fn unregister_composite_kind(
        &mut self,
        owner: ExtensionKey,
        kind: &str,
        cx: &mut App,
    ) {
        if self.composite_kinds.get(kind) != Some(&owner) {
            return;
        }
        self.composite_kinds.remove(kind);
        let instances = self.owned_composites.entry(owner).or_default();
        let (closing, kept) = std::mem::take(instances)
            .into_iter()
            .partition(|instance| instance.kind == kind);
        *instances = kept;
        for instance in closing {
            if let Some(target) = instance.current_target(cx) {
                product::operations::close_presentation_unattended(target, cx);
            }
        }
    }

    /// The spec of `layout`, whose buffers, documents, and views must be
    /// `owner`'s.
    pub(super) fn composite_spec(
        &self,
        owner: ExtensionKey,
        scope: Option<&str>,
        layout: LayoutWire,
        cx: &App,
    ) -> Result<GroupSpec, OpenError> {
        let mut leaf = |content: &ContentWire| match content {
            ContentWire::Editor {
                buffer: Some(buffer),
                placeholder,
                frame,
                follow,
                ..
            } => self
                .extension_buffers
                .get(&BufferHandle::new(*buffer))
                .filter(|state| state.owner() == owner)
                .map(|state| ContentSpec::Editor {
                    buffer: state.model.clone(),
                    document: None,
                    placeholder: placeholder.clone(),
                    view: scope.map(str::to_owned),
                    frame: *frame,
                    follow: *follow,
                })
                .ok_or(OpenError::BufferClosed),
            ContentWire::Editor {
                document: Some(identity),
                placeholder,
                frame,
                follow,
                ..
            } => product::operations::document_model(identity, cx).map(|(document, buffer)| {
                ContentSpec::Editor {
                    buffer,
                    document: Some(document),
                    placeholder: placeholder.clone(),
                    view: scope.map(str::to_owned),
                    frame: *frame,
                    follow: *follow,
                }
            }),
            ContentWire::Editor { .. } => Err(AccessError::InvalidTarget.into()),
            ContentWire::Tree { view, .. } => self
                .embedded_view(view, owner, ViewContentKind::Tree)
                .map(|_| ContentSpec::Tree(view.clone())),
            ContentWire::Web { view } => self
                .owned_web_view(owner, *view)
                .map(ContentSpec::Web)
                .ok_or(OpenError::WebViewClosed),
            ContentWire::Connector(connector) => Ok(ContentSpec::Connector(connector.clone())),
            ContentWire::Controls { items, align, wrap } => Ok(ContentSpec::Controls {
                items: items.clone(),
                align: *align,
                wrap: *wrap,
            }),
            ContentWire::Spacer => Ok(ContentSpec::Spacer),
            ContentWire::Row { .. } | ContentWire::Column { .. } | ContentWire::Tabs { .. } => {
                Err(AccessError::InvalidTarget.into())
            }
        };
        // The root is a row or column, so its spec is a group.
        let ContentSpec::Group(layout) = layout.spec(&mut leaf)?.content else {
            return Err(AccessError::InvalidTarget.into());
        };
        Ok(layout)
    }

    pub(crate) fn open_composite(
        &mut self,
        owner: ExtensionKey,
        destination: DocumentDestination,
        opening: CompositeOpening,
        cx: &mut Context<Self>,
    ) -> Result<PresentationTarget, OpenError> {
        let CompositeOpening {
            kind,
            tab,
            layout,
            preview,
            beside,
            focus,
        } = opening;
        if self.composite_kinds.get(&kind) != Some(&owner) {
            return Err(AccessError::InvalidTarget.into());
        }
        let layout = self.composite_spec(owner, Some(&kind), layout, &*cx)?;
        if !layout.places_web_views(None, cx) {
            return Err(OpenError::WebViewInUse);
        }
        let shown = tab.clone().tab()?;
        // A folder configuration's kinds open only where its root is held.
        product::operations::destination_shows(owner, &destination, cx)?;
        let (target, window, hosted) = product::operations::open_composite(
            destination,
            shown,
            layout,
            preview,
            beside,
            focus,
            cx,
        )?;
        for view in hosted {
            let kind = view.kind(cx);
            self.attach_view(kind, window.clone(), view, cx);
        }
        self.owned_composites
            .entry(owner)
            .or_default()
            .push(OwnedComposite {
                kind,
                target: target.clone(),
                composite: product::operations::composite_id(&target, cx)
                    .ok_or(AccessError::InvalidTarget)?,
                tab,
            });
        Ok(target)
    }

    /// What a popover shows: the toolbar and layout, whose buffers, documents,
    /// and views must be `owner`'s.
    pub(crate) fn popover_content(
        &self,
        owner: ExtensionKey,
        options: PopoverOptions,
        cx: &App,
    ) -> Result<PopoverContentSpec, OpenError> {
        Ok(PopoverContentSpec {
            spec: PopoverSpec {
                anchor: options.anchor,
                width: options.width,
                focus: options.focus,
            },
            toolbar: options.toolbar,
            layout: self.composite_spec(owner, options.view.as_deref(), options.layout, cx)?,
        })
    }

    /// What a zone shows: the toolbar and layout, whose buffers, documents,
    /// and views must be `owner`'s.
    pub(crate) fn zone_content(
        &self,
        owner: ExtensionKey,
        options: ZoneOptions,
        cx: &App,
    ) -> Result<ZoneContentSpec, OpenError> {
        Ok(ZoneContentSpec {
            spec: ZoneSpec {
                line: options.line.saturating_size(),
                focus: options.focus,
                gutter: options.gutter,
            },
            toolbar: options.toolbar,
            layout: self.composite_spec(owner, options.view.as_deref(), options.layout, cx)?,
        })
    }

    /// Whether `owner` registered an embedded view `id` with `content`.
    fn embedded_view(
        &self,
        id: &str,
        owner: ExtensionKey,
        content: ViewContentKind,
    ) -> Result<(), OpenError> {
        match self.semantics.embedded_content(id, owner) {
            Some(found) if found == content => Ok(()),
            _ => Err(AccessError::InvalidTarget.into()),
        }
    }

    /// Where the tab of the instance `owner` opened as `opened` is now, which
    /// is where moving it between panes leaves it; an error once it is closed
    /// or when `owner` opened no such instance.
    pub(crate) fn current_composite_target(
        &self,
        owner: ExtensionKey,
        opened: &PresentationTarget,
        cx: &App,
    ) -> Result<PresentationTarget, OpenError> {
        self.owned_composites
            .get(&owner)
            .and_then(|owned| owned.iter().find(|instance| &instance.target == opened))
            .and_then(|instance| instance.current_target(cx))
            .ok_or_else(|| AccessError::InvalidTarget.into())
    }

    /// Make the preview tab of an instance `owner` opened regular.
    pub(crate) fn keep_composite(
        &mut self,
        owner: ExtensionKey,
        target: &PresentationTarget,
        cx: &mut App,
    ) -> Result<(), OpenError> {
        let target = self.current_composite_target(owner, target, cx)?;
        product::operations::keep_composite(&target, cx)
    }

    /// Show the tab of an instance `owner` opened, focusing it when `focus`.
    pub(crate) fn activate_composite(
        &mut self,
        owner: ExtensionKey,
        target: &PresentationTarget,
        focus: bool,
        cx: &mut App,
    ) -> Result<(), OpenError> {
        let target = self.current_composite_target(owner, target, cx)?;
        product::operations::activate_composite(&target, focus, cx)
    }

    /// Change what the tab shows and, when it is given, the layout. A failed
    /// update changes nothing.
    pub(crate) fn update_composite(
        &mut self,
        owner: ExtensionKey,
        changes: UpdateCompositeArguments,
        cx: &mut Context<Self>,
    ) -> Result<(), OpenError> {
        let UpdateCompositeArguments {
            target: opened,
            title,
            icon,
            resource,
            tooltip,
            toolbar,
            scroll_link,
            layout,
        } = changes;
        let target = self.current_composite_target(owner, &opened, cx)?;
        let (kind, mut tab) = self
            .owned_composites
            .get(&owner)
            .and_then(|owned| owned.iter().find(|instance| instance.target == opened))
            .map(|instance| (instance.kind.clone(), instance.tab.clone()))
            .ok_or(AccessError::InvalidTarget)?;
        if let Some(title) = title {
            tab.title = title;
        }
        icon.apply(&mut tab.icon);
        resource.apply(&mut tab.resource);
        tooltip.apply(&mut tab.tooltip);
        if let Some(toolbar) = toolbar {
            tab.toolbar = toolbar;
        }
        scroll_link.apply(&mut tab.link);
        let layout = layout
            .map(|layout| self.composite_spec(owner, Some(&kind), layout, &*cx))
            .transpose()?;
        let (window, hosted) =
            product::operations::update_composite(&target, tab.clone().tab()?, layout, cx)?;
        if let Some(instance) = self
            .owned_composites
            .get_mut(&owner)
            .and_then(|owned| owned.iter_mut().find(|instance| instance.target == opened))
        {
            instance.tab = tab;
        }
        for view in hosted {
            let kind = view.kind(cx);
            self.attach_view(kind, window.clone(), view, cx);
        }
        Ok(())
    }

    /// Close the instances in `window` whose owner does not show in a window
    /// holding `roots`.
    pub(super) fn close_composites_hidden_in(
        &mut self,
        window: &str,
        roots: &[knot_model::resource::ResourceUri],
        owners: &knot_model::folder_config::OwnerScope,
        cx: &mut App,
    ) {
        for (owner, instances) in &mut self.owned_composites {
            if owners.visible_in(*owner, roots) {
                continue;
            }
            let (closing, kept) = std::mem::take(instances)
                .into_iter()
                .partition(|instance| instance.target.pane.window.window == window);
            *instances = kept;
            for instance in closing {
                if let Some(target) = instance.current_target(cx) {
                    product::operations::close_presentation_unattended(target, cx);
                }
            }
        }
    }

    /// End the kinds and instances one lifecycle owns.
    pub(super) fn release_composites_of(&mut self, owner: ExtensionKey, cx: &mut App) {
        self.composite_kinds
            .retain(|_, kind_owner| *kind_owner != owner);
        for instance in self.owned_composites.remove(&owner).unwrap_or_default() {
            if let Some(target) = instance.current_target(cx) {
                product::operations::close_presentation_unattended(target, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_limits_reach_the_spec() {
        let wire = layout(
            r#"{"type":"column","children":[
                {"type":"editor","buffer":1,"maxLines":5},
                {"type":"tree","view":"t","maxRows":7},
                {"type":"editor","buffer":2}]}"#,
        );
        let ContentSpec::Group(group) = wire
            .spec(&mut |content| match content {
                ContentWire::Tree { view, .. } => Ok::<_, ()>(ContentSpec::Tree(view.clone())),
                _ => Ok(ContentSpec::Tree(String::new())),
            })
            .unwrap()
            .content
        else {
            panic!("a group");
        };
        let limits: Vec<_> = group.members.iter().map(|member| member.limit).collect();
        assert_eq!(limits, [Some(5), Some(7), None]);
    }

    fn problem(result: Result<(), DecodeError>) -> String {
        match result {
            Ok(()) => String::new(),
            Err(DecodeError::Field(error)) => {
                assert!(!error.out_of_range);
                error.to_string()
            }
            Err(error) => panic!("a field error: {error:?}"),
        }
    }

    /// The problem of a layout that a tab gives as JSON, or none.
    fn checked(json: &str) -> String {
        problem(layout(json).check(Surface::Tab))
    }

    #[test]
    fn fit_sizes_only_members_of_a_column() {
        let tree = |parent: &str| {
            format!(
                r#"{{"type":"{parent}","children":[{{"type":"tree","view":"t","size":"fit"}}]}}"#
            )
        };
        assert_eq!(checked(&tree("column")), "");
        assert_eq!(
            checked(&tree("row")),
            r#"children[0].size can be "fit" only in a column"#
        );
        assert_eq!(
            checked(&format!(
                r#"{{"type":"row","children":[{{"type":"tabs","children":[{}]}}]}}"#,
                r#"{"type":"tree","view":"t","title":"T","size":"fit"}"#
            )),
            r#"children[0].children[0].size can be "fit" only in a column"#
        );
    }

    #[test]
    fn a_max_width_belongs_to_a_row_or_column_and_reaches_its_spec() {
        let json = r#"{"type":"column","maxWidth":560,"children":[
            {"type":"row","maxWidth":200,"children":[{"type":"tree","view":"t"}]}]}"#;
        assert_eq!(checked(json), "");
        let wire = layout(json);
        let ContentSpec::Group(root) = wire
            .spec(&mut |_| Ok::<_, ()>(ContentSpec::Tree(String::new())))
            .unwrap()
            .content
        else {
            panic!("a group");
        };
        let ContentSpec::Group(inner) = &root.members[0].content else {
            panic!("a group");
        };
        assert_eq!((root.max_width, inner.max_width), (Some(560.), Some(200.)));
        assert_eq!(
            checked(r#"{"type":"column","children":[{"type":"tree","view":"t","maxWidth":5}]}"#),
            "children[0].maxWidth is only for a row or column"
        );
        assert_eq!(
            checked(r#"{"type":"column","maxWidth":0,"children":[{"type":"tree","view":"t"}]}"#),
            "maxWidth must be positive"
        );
    }

    #[test]
    fn dividers_belong_to_a_row_or_column_and_reach_its_spec() {
        let json = r#"{"type":"column","dividers":false,"children":[
            {"type":"row","children":[{"type":"tree","view":"t"}]}]}"#;
        assert_eq!(checked(json), "");
        let wire = layout(json);
        let ContentSpec::Group(root) = wire
            .spec(&mut |_| Ok::<_, ()>(ContentSpec::Tree(String::new())))
            .unwrap()
            .content
        else {
            panic!("a group");
        };
        let ContentSpec::Group(inner) = &root.members[0].content else {
            panic!("a group");
        };
        assert_eq!((root.dividers, inner.dividers), (false, true));
        assert_eq!(
            checked(
                r#"{"type":"column","children":[{"type":"tree","view":"t","dividers":false}]}"#
            ),
            "children[0].dividers is only for a row or column"
        );
    }

    #[test]
    fn continuous_navigation_belongs_to_a_column_and_reaches_its_spec() {
        let json = r#"{"type":"column","navigation":"continuous","children":[
            {"type":"column","children":[{"type":"tree","view":"t"}]}]}"#;
        assert_eq!(checked(json), "");
        let wire = layout(json);
        let ContentSpec::Group(root) = wire
            .spec(&mut |_| Ok::<_, ()>(ContentSpec::Tree(String::new())))
            .unwrap()
            .content
        else {
            panic!("a group");
        };
        let ContentSpec::Group(inner) = &root.members[0].content else {
            panic!("a group");
        };
        assert_eq!((root.continuous, inner.continuous), (true, false));
        assert_eq!(
            checked(
                r#"{"type":"row","navigation":"continuous","children":[{"type":"tree","view":"t"}]}"#
            ),
            "navigation is only for a column"
        );
    }

    #[test]
    fn a_spacer_has_no_key_focus_or_fit_and_is_not_in_tabs_or_popovers() {
        let column = |spacer: &str| {
            format!(r#"{{"type":"column","children":[{{"type":"tree","view":"t"}},{spacer}]}}"#)
        };
        assert_eq!(
            checked(&column(r#"{"type":"spacer","size":{"pixels":8}}"#)),
            ""
        );
        for spacer in [
            r#"{"type":"spacer","key":"s"}"#,
            r#"{"type":"spacer","focused":true}"#,
            r#"{"type":"spacer","size":"fit"}"#,
        ] {
            assert!(
                checked(&column(spacer)).starts_with("children[1] is a spacer"),
                "{spacer}"
            );
        }
        assert_eq!(
            checked(&column(r#"{"type":"spacer","size":{"pixels":0}}"#)),
            "children[1].size must be positive"
        );
        assert!(
            checked(
                r#"{"type":"row","children":[{"type":"tabs","children":[{"type":"spacer","title":"S"}]}]}"#
            )
            .contains("is a spacer")
        );
        let wire = layout(&column(r#"{"type":"spacer"}"#));
        assert!(wire.check(Surface::Popover).is_err());
    }

    #[test]
    fn a_web_view_is_a_view_of_a_layout_but_not_of_a_popover() {
        let wire = layout(r#"{"type":"row","children":[{"type":"web","view":1}]}"#);
        assert_eq!(problem(wire.check(Surface::Tab)), "");
        assert_eq!(
            problem(wire.check(Surface::Popover)),
            "children[0] must not be a web view in a popover, zone or modal"
        );
    }

    #[test]
    fn a_layout_finds_a_web_view_at_any_depth() {
        let group = |child: &str| {
            layout(&format!(
                r#"{{"type":"row","children":[{{"type":"column","children":[{child}]}}]}}"#
            ))
        };
        assert!(group(r#"{"type":"web","view":1}"#).has_web_view());
        assert!(!group(r#"{"type":"tree","view":"t"}"#).has_web_view());
    }

    fn layout(json: &str) -> LayoutWire {
        decoded(serde_json::from_str(json).unwrap()).unwrap()
    }

    fn decoded(value: serde_json::Value) -> Result<LayoutWire, DecodeError> {
        knot_protocol::arguments::decode_test_value(&value)
    }

    #[test]
    fn a_layout_holds_every_type_of_member() {
        let value = serde_json::json!({ "type": "column", "maxWidth": 560, "children": [
            { "type": "row", "size": { "pixels": 80 }, "resize": "top", "children": [
                { "type": "editor", "key": "a", "buffer": 1, "maxLines": 5, "frame": true },
                { "type": "connector", "first": "a", "second": "b", "links": [{
                    "first": { "start": 0, "end": 1 },
                    "second": { "start": 2, "end": 2 },
                    "color": "c",
                    "actions": [{ "edge": "second", "icon": "i", "label": "l", "command": "x" }],
                }] },
                { "type": "editor", "key": "b", "document": "d" },
            ] },
            { "type": "tabs", "selected": "t", "change": { "command": "x" }, "children": [
                { "type": "tree", "key": "t", "title": "T", "view": "v", "maxRows": 7,
                    "close": { "command": "x", "arguments": [1.0] } },
            ] },
            { "type": "spacer" },
            { "type": "controls", "align": "center", "items": [
                { "type": "label", "size": 1.5, "text": [
                    { "text": "a", "fontWeight": 700, "command": "x",
                        "options": [{ "id": "1", "label": "One", "selected": true }] },
                ] },
                { "type": "icon", "icon": { "file": "a.rs" }, "size": 16 },
                { "type": "checkbox", "label": "l", "command": "x", "checked": true },
                { "type": "button", "label": "l", "command": "x", "primary": true },
                { "type": "dropdown", "label": "l", "icon": "i", "command": "x", "options": [] },
            ] },
        ] });
        assert_eq!(
            problem(decoded(value).and_then(|layout| layout.check(Surface::Modal))),
            ""
        );
    }

    #[test]
    fn a_wrong_member_is_named_by_its_path() {
        let column = |member: &str| {
            let json = format!(r#"{{"type":"column","children":[{{"type":"spacer"}},{member}]}}"#);
            problem(
                decoded(serde_json::from_str(&json).unwrap())
                    .and_then(|layout| layout.check(Surface::Modal)),
            )
        };
        for (member, expected) in [
            (r#"{"type":"tree","view":"v","maxRows":3}"#, ""),
            (
                r#"{"type":"editor","buffer":1,"maxRows":3}"#,
                r#"children[1].maxRows is only for a member of type "tree""#,
            ),
            (
                r#"{"type":"editor","buffer":1,"maxLines":0}"#,
                "children[1].maxLines must be a positive integer",
            ),
            (
                r#"{"type":"editor","buffer":1,"document":"d"}"#,
                "children[1] must show either a buffer or a document",
            ),
            (
                r#"{"type":"tree","view":"v","size":{"weight":1,"pixels":2}}"#,
                r#"children[1].size must be "fit", { weight } or { pixels }"#,
            ),
            (
                r#"{"type":"tree","view":"v","resize":"r"}"#,
                "children[1].resize requires a size in pixels",
            ),
            (
                r#"{"type":"controls","items":[{"type":"icon","icon":"i","size":4}]}"#,
                "children[1].items[0].size must be from 8 to 512",
            ),
            (
                r#"{"type":"controls","items":[{"type":"label","selectable":true,"text":[{"text":"a","command":"x"}]}]}"#,
                "children[1].items[0].selectable requires a label without links",
            ),
            (
                r#"{"type":"tabs","change":{"command":"x"},"children":[{"type":"tree","view":"v","title":"T"}]}"#,
                "children[1].change requires a key on every member",
            ),
            (
                r#"{"type":"connector","first":"a","second":"b","links":[]}"#,
                "arguments has a connector that does not join two of its editors by key",
            ),
            (
                r#"{"type":"connector","first":"a","second":"b","links":[{"color":"c","first":{"start":1,"end":0},"second":{"start":0,"end":0}}]}"#,
                "children[1].links[0].first must not end before it starts",
            ),
        ] {
            assert_eq!(column(member), expected);
        }
    }
}
