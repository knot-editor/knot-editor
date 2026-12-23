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
};
use serde::Deserialize;
use std::collections::HashSet;

use super::ProductExtensionHost;
use super::handlers::{AccessError, OpenError};
use crate::app::composite_view::{CompositeTab, ScrollLink};
use crate::app::extensions::semantics::SemanticError;
use crate::app::product;
use crate::app::view_controls::{ControlItem, RowAlign};
use crate::app::view_layout::{
    Arrangement, CONNECTOR_WIDTH, ConnectorEdge, ConnectorSpec, ContentSpec, GroupSpec,
    LayoutCommand, LayoutSize, MemberSpec, TabsSpec, ToolbarButton,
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

/// What `openComposite` and `updateComposite` set on a tab and its toolbar.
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

/// One member of a layout as the package sends it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LayoutWire {
    /// Names the member across layout updates.
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    size: Option<SizeWire>,
    #[serde(default)]
    focused: bool,
    /// The label of a member of tabs.
    #[serde(default)]
    title: Option<String>,
    /// What closing the tab of a member of tabs runs.
    #[serde(default)]
    close: Option<LayoutCommand>,
    /// Names the size the user drags a pixel-sized member to.
    #[serde(default)]
    resize: Option<String>,
    /// The widest a row or column is, centered in its place.
    #[serde(default)]
    max_width: Option<f32>,
    /// How arrows move between the trees of a column.
    #[serde(default)]
    navigation: Option<NavigationWire>,
    /// Whether a line separates the members of a row or column.
    #[serde(default)]
    dividers: Option<bool>,
    #[serde(flatten)]
    content: ContentWire,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum NavigationWire {
    /// Past a tree's first or last row, arrows move to the tree member
    /// before or after it.
    Continuous,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ContentWire {
    /// An editor on a buffer of `buffers.create` or on a document, by
    /// identity.
    Editor {
        #[serde(default)]
        buffer: Option<u64>,
        #[serde(default)]
        document: Option<String>,
        #[serde(default)]
        max_lines: Option<u32>,
        /// Muted text shown while the buffer is empty.
        #[serde(default)]
        placeholder: Option<String>,
        /// Whether the editor draws as a text field.
        #[serde(default)]
        frame: bool,
        /// Whether the editor shows the end of its text after each change.
        #[serde(default)]
        follow: bool,
    },
    /// A tree of the embedded view of this ID.
    Tree {
        view: String,
        #[serde(default)]
        max_rows: Option<u32>,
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
        #[serde(default)]
        align: RowAlign,
        /// Whether an item that does not fit moves to a new line.
        #[serde(default = "wraps")]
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
        #[serde(default)]
        selected: Option<String>,
        /// What the user showing another member runs.
        #[serde(default)]
        change: Option<LayoutCommand>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum SizeWire {
    Weight(f32),
    Pixels(f32),
    /// As tall as the member's content, in a column.
    Fit,
}

impl Default for SizeWire {
    fn default() -> Self {
        Self::Weight(1.)
    }
}

fn wraps() -> bool {
    true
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

    /// The root of a layout is a row or column with at least one view
    /// beneath it, at most one member asking for focus per group, sizes that
    /// are positive and finite, `fit` only in a column, a maximum width that
    /// is positive and finite and only on a row or column, a navigation only
    /// on a column, dividers only on a row or column, a title on exactly the members of tabs, keys
    /// that are not empty and name one member each, and connectors that join
    /// two editors by key and have no key, focus, or tabs of their own,
    /// controls that have no key, size, focus, or tabs either and are not
    /// in a popover, spacers that have no key, focus, or fit size and are
    /// in no tabs or popover, and web views that are not in a popover either.
    ///
    /// A popover's or modal's layout may hold no view; a popover's may hold
    /// no control either, leaving only its toolbar. A modal's may hold
    /// controls and spacers.
    pub(crate) fn check(&self, surface: Surface) -> Result<(), &'static str> {
        #[derive(Default)]
        struct Seen {
            keys: HashSet<String>,
            editors: HashSet<String>,
            connectors: Vec<(String, String)>,
        }
        fn check(
            node: &LayoutWire,
            root: bool,
            in_tabs: bool,
            surface: Surface,
            seen: &mut Seen,
        ) -> Result<usize, &'static str> {
            let popover = surface == Surface::Popover;
            if let Some(key) = &node.key
                && (key.is_empty() || !seen.keys.insert(key.clone()))
            {
                return Err("a composite key is not empty and names one member");
            }
            if let SizeWire::Weight(value) | SizeWire::Pixels(value) = node.size.unwrap_or_default()
                && (!value.is_finite() || value <= 0.)
            {
                return Err("composite size must be a positive number");
            }
            if let Some(width) = node.max_width
                && (!width.is_finite()
                    || width <= 0.
                    || !matches!(
                        node.content,
                        ContentWire::Row { .. } | ContentWire::Column { .. }
                    ))
            {
                return Err("only a row or column has a maxWidth, a positive number");
            }
            if node.navigation.is_some() && !matches!(node.content, ContentWire::Column { .. }) {
                return Err("only a column has a navigation");
            }
            if node.dividers.is_some()
                && !matches!(
                    node.content,
                    ContentWire::Row { .. } | ContentWire::Column { .. }
                )
            {
                return Err("only a row or column has dividers");
            }
            match (in_tabs, &node.title) {
                (true, None) => return Err("a composite tab needs a title"),
                (false, Some(_)) => return Err("only a member of tabs has a title"),
                _ => {}
            }
            if !in_tabs && node.close.is_some() {
                return Err("only a member of tabs has a close command");
            }
            if let ContentWire::Tabs {
                children,
                selected,
                change,
            } = &node.content
            {
                if selected.is_some() && !children.iter().any(|child| child.key == *selected) {
                    return Err("selected tabs name the key of a member");
                }
                if change.is_some() && children.iter().any(|child| child.key.is_none()) {
                    return Err("tabs with a change command have members with keys");
                }
            }
            if let ContentWire::Editor {
                buffer, document, ..
            } = &node.content
            {
                if buffer.is_some() == document.is_some() {
                    return Err("a composite editor shows a buffer or a document");
                }
                if let Some(key) = &node.key {
                    seen.editors.insert(key.clone());
                }
            }
            if surface != Surface::Tab && matches!(node.content, ContentWire::Web { .. }) {
                return Err("a web view is not in a popover or zone");
            }
            if matches!(node.content, ContentWire::Controls { .. }) {
                if node.key.is_some() || node.size.is_some() || node.focused || in_tabs || popover {
                    return Err(
                        "composite controls have no key, size, or focus and are not in tabs or popovers",
                    );
                }
                return Ok(0);
            }
            if matches!(node.content, ContentWire::Spacer) {
                if node.key.is_some()
                    || node.focused
                    || in_tabs
                    || popover
                    || node.size == Some(SizeWire::Fit)
                {
                    return Err(
                        "a composite spacer has no key or focus, is not fit, and is not in tabs or popovers",
                    );
                }
                return Ok(0);
            }
            if let ContentWire::Connector(connector) = &node.content {
                if node.key.is_some() || node.focused || in_tabs {
                    return Err("a composite connector has no key or focus and is not in tabs");
                }
                if connector.links.iter().any(|link| {
                    [ConnectorEdge::First, ConnectorEdge::Second]
                        .iter()
                        .any(|edge| {
                            link.actions
                                .iter()
                                .filter(|action| action.edge == *edge)
                                .count()
                                > 1
                        })
                }) {
                    return Err("a connector link has at most one action at each edge");
                }
                seen.connectors
                    .push((connector.first.clone(), connector.second.clone()));
                return Ok(0);
            }
            let group = node.children();
            if root
                && (node.focused
                    || group.is_none_or(|(arrangement, _)| arrangement == Arrangement::Tabs))
            {
                return Err("composite layout must be a row or column");
            }
            let Some((arrangement, children)) = group else {
                return Ok(1);
            };
            if children.iter().filter(|child| child.focused).count() > 1 {
                return Err("a composite group has one focused member");
            }
            if arrangement != Arrangement::Column
                && children
                    .iter()
                    .any(|child| child.size == Some(SizeWire::Fit))
            {
                return Err("only a member of a column fits its content");
            }
            children.iter().try_fold(0, |views, child| {
                Ok(views
                    + check(
                        child,
                        false,
                        arrangement == Arrangement::Tabs,
                        surface,
                        seen,
                    )?)
            })
        }
        let mut seen = Seen::default();
        let views = check(self, true, false, surface, &mut seen)?;
        if seen.connectors.iter().any(|(first, second)| {
            first == second || !seen.editors.contains(first) || !seen.editors.contains(second)
        }) {
            return Err("a composite connector joins two editors of the layout by key");
        }
        match views {
            0 if surface == Surface::Tab => Err("composite layout needs a view"),
            _ => Ok(()),
        }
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
            },
            content,
        })
    }
}

/// What `openPopover` sets besides its layout.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PopoverOptions {
    /// The view ID whose settings the layout's editors resolve in.
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub width: PopoverWidth,
    #[serde(default)]
    pub focus: bool,
    pub toolbar: Vec<ToolbarButton>,
}

/// What `openZone` sets besides its line and layout.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ZoneOptions {
    /// The view ID whose settings the layout's editors resolve in.
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub focus: bool,
    #[serde(default)]
    pub gutter: Option<String>,
    pub toolbar: Vec<ToolbarButton>,
}

pub(super) struct OwnedComposite {
    kind: String,
    /// The target the instance opened with, which names it to its owner.
    target: PresentationTarget,
    /// Its identity, which stays the same when its tab moves to another pane.
    composite: knot_model::workbench::CompositeViewId,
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
        let tab = tab.tab()?;
        // A folder configuration's kinds open only where its root is held.
        product::operations::destination_shows(owner, &destination, cx)?;
        let (target, window, hosted) = product::operations::open_composite(
            destination,
            tab,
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
            });
        Ok(target)
    }

    /// What a popover anchored to `anchor` shows: the toolbar and layout,
    /// whose buffers, documents, and views must be `owner`'s.
    pub(crate) fn popover_content(
        &self,
        owner: ExtensionKey,
        anchor: std::ops::Range<u32>,
        options: PopoverOptions,
        layout: LayoutWire,
        cx: &App,
    ) -> Result<PopoverContentSpec, OpenError> {
        let spec = PopoverSpec {
            anchor,
            width: options.width,
            focus: options.focus,
        };
        if spec.problem().is_some() {
            return Err(AccessError::InvalidTarget.into());
        }
        Ok(PopoverContentSpec {
            spec,
            toolbar: options.toolbar,
            layout: self.composite_spec(owner, options.view.as_deref(), layout, cx)?,
        })
    }

    /// What a zone above line `line` shows: the toolbar and layout, whose
    /// buffers, documents, and views must be `owner`'s.
    pub(crate) fn zone_content(
        &self,
        owner: ExtensionKey,
        line: u32,
        options: ZoneOptions,
        layout: LayoutWire,
        cx: &App,
    ) -> Result<ZoneContentSpec, OpenError> {
        Ok(ZoneContentSpec {
            spec: ZoneSpec {
                line: line as usize,
                focus: options.focus,
                gutter: options.gutter,
            },
            toolbar: options.toolbar,
            layout: self.composite_spec(owner, options.view.as_deref(), layout, cx)?,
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

    /// Replace what the tab shows and, when `layout` is given, the layout.
    pub(crate) fn update_composite(
        &mut self,
        owner: ExtensionKey,
        target: &PresentationTarget,
        tab: CompositeTabSpec,
        layout: Option<LayoutWire>,
        cx: &mut Context<Self>,
    ) -> Result<(), OpenError> {
        let kind = self
            .owned_composites
            .get(&owner)
            .and_then(|owned| owned.iter().find(|instance| &instance.target == target))
            .map(|instance| instance.kind.clone())
            .ok_or(AccessError::InvalidTarget)?;
        let target = self.current_composite_target(owner, target, cx)?;
        let layout = layout
            .map(|layout| self.composite_spec(owner, Some(&kind), layout, &*cx))
            .transpose()?;
        let (window, hosted) =
            product::operations::update_composite(&target, tab.tab()?, layout, cx)?;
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
        let wire: LayoutWire = serde_json::from_str(
            r#"{"type":"column","children":[
                {"type":"editor","buffer":1,"maxLines":5},
                {"type":"tree","view":"t","maxRows":7},
                {"type":"editor","buffer":2}]}"#,
        )
        .unwrap();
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

    fn checked(json: &str) -> Result<(), &'static str> {
        serde_json::from_str::<LayoutWire>(json)
            .unwrap()
            .check(Surface::Tab)
    }

    #[test]
    fn fit_sizes_only_members_of_a_column() {
        let tree = |parent: &str| {
            format!(
                r#"{{"type":"{parent}","children":[{{"type":"tree","view":"t","size":"fit"}}]}}"#
            )
        };
        assert_eq!(checked(&tree("column")), Ok(()));
        let refused = Err("only a member of a column fits its content");
        assert_eq!(checked(&tree("row")), refused);
        assert_eq!(
            checked(&format!(
                r#"{{"type":"row","children":[{{"type":"tabs","children":[{}]}}]}}"#,
                r#"{"type":"tree","view":"t","title":"T","size":"fit"}"#
            )),
            refused
        );
    }

    #[test]
    fn a_max_width_belongs_to_a_row_or_column_and_reaches_its_spec() {
        let json = r#"{"type":"column","maxWidth":560,"children":[
            {"type":"row","maxWidth":200,"children":[{"type":"tree","view":"t"}]}]}"#;
        assert_eq!(checked(json), Ok(()));
        let wire: LayoutWire = serde_json::from_str(json).unwrap();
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
        let refused = Err("only a row or column has a maxWidth, a positive number");
        assert_eq!(
            checked(r#"{"type":"column","children":[{"type":"tree","view":"t","maxWidth":5}]}"#),
            refused
        );
        assert_eq!(
            checked(r#"{"type":"column","maxWidth":0,"children":[{"type":"tree","view":"t"}]}"#),
            refused
        );
    }

    #[test]
    fn dividers_belong_to_a_row_or_column_and_reach_its_spec() {
        let json = r#"{"type":"column","dividers":false,"children":[
            {"type":"row","children":[{"type":"tree","view":"t"}]}]}"#;
        assert_eq!(checked(json), Ok(()));
        let wire: LayoutWire = serde_json::from_str(json).unwrap();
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
            Err("only a row or column has dividers")
        );
    }

    #[test]
    fn continuous_navigation_belongs_to_a_column_and_reaches_its_spec() {
        let json = r#"{"type":"column","navigation":"continuous","children":[
            {"type":"column","children":[{"type":"tree","view":"t"}]}]}"#;
        assert_eq!(checked(json), Ok(()));
        let wire: LayoutWire = serde_json::from_str(json).unwrap();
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
            Err("only a column has a navigation")
        );
    }

    #[test]
    fn a_spacer_has_no_key_focus_or_fit_and_is_not_in_tabs_or_popovers() {
        let column = |spacer: &str| {
            format!(r#"{{"type":"column","children":[{{"type":"tree","view":"t"}},{spacer}]}}"#)
        };
        assert_eq!(
            checked(&column(r#"{"type":"spacer","size":{"pixels":8}}"#)),
            Ok(())
        );
        for spacer in [
            r#"{"type":"spacer","key":"s"}"#,
            r#"{"type":"spacer","focused":true}"#,
            r#"{"type":"spacer","size":"fit"}"#,
        ] {
            assert!(checked(&column(spacer)).is_err(), "{spacer}");
        }
        assert!(checked(&column(r#"{"type":"spacer","size":{"pixels":0}}"#)).is_err());
        assert!(
            checked(
                r#"{"type":"row","children":[{"type":"tabs","children":[{"type":"spacer","title":"S"}]}]}"#
            )
            .is_err()
        );
        let wire: LayoutWire = serde_json::from_str(&column(r#"{"type":"spacer"}"#)).unwrap();
        assert!(wire.check(Surface::Popover).is_err());
    }

    #[test]
    fn a_web_view_is_a_view_of_a_layout_but_not_of_a_popover() {
        let wire: LayoutWire =
            serde_json::from_str(r#"{"type":"row","children":[{"type":"web","view":1}]}"#).unwrap();
        assert_eq!(wire.check(Surface::Tab), Ok(()));
        assert_eq!(
            wire.check(Surface::Popover),
            Err("a web view is not in a popover or zone")
        );
    }
}
