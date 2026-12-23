//! A tool window whose layout of views a package describes and replaces per
//! window.
//!
//! The package registers a view with layout content and sends the layout and
//! toolbar to each window with `update`. The window owns the views the layout
//! holds, which are ordinary views, so commands, keymaps, and editor-driven
//! packages work in them as anywhere else. Until the first layout arrives the
//! tool window is empty.

use std::rc::Rc;
use std::sync::atomic::Ordering;

use gpui::{prelude::*, *};
use knot_protocol::ViewId;

use super::running::track_index;
use super::view_layout::{
    GroupSpec, Layout, LayoutChange, RunCommand, Shared, Sizing, ToolbarButton, toolbar_items,
};
use super::view_tree::{ViewFocusChanged, ViewKind, ViewNode, ViewTree, ViewTreeChanged};
use super::workbench::CommandView;

/// Which view commands act on in a layout tool window, which stays the same
/// while the layout is replaced and is empty before the first one.
#[derive(Clone, Default)]
pub(crate) struct LayoutTarget(Rc<std::cell::RefCell<Option<Rc<Shared>>>>);

impl LayoutTarget {
    /// The view that has focus in the layout, if it has views.
    pub(crate) fn command_view(&self) -> Option<CommandView> {
        Some(self.0.borrow().as_ref()?.focused_leaf().command_view())
    }

    /// The layout's views and focus, once it has views.
    pub(crate) fn shared(&self) -> Option<Rc<Shared>> {
        self.0.borrow().clone()
    }
}

/// One contributed layout tool window in a window.
pub(crate) struct LayoutView {
    view_id: String,
    instance_id: ViewId,
    window: String,
    sizing: Sizing,
    toolbar: Vec<ToolbarButton>,
    /// The toolbar button whose command is running.
    running: Option<usize>,
    layout: Option<Layout>,
    target: LayoutTarget,
    focus: FocusHandle,
    /// Runs the commands of the controls where no workbench window does.
    commands: Option<RunCommand>,
}

impl LayoutView {
    pub(crate) fn new(
        view_id: impl Into<String>,
        window: impl Into<String>,
        sizing: Sizing,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this, cx| {
            if let Some(layout) = &mut this.layout {
                let hosted = layout.take_hosted();
                crate::app::view_layout::detach_views(hosted, cx);
            }
        })
        .detach();
        Self {
            view_id: view_id.into(),
            instance_id: ViewId::new(
                super::tree_view::NEXT_VIEW_ID.fetch_add(1, Ordering::Relaxed),
            ),
            window: window.into(),
            sizing,
            toolbar: Vec::new(),
            running: None,
            layout: None,
            target: LayoutTarget::default(),
            focus: cx.focus_handle(),
            commands: None,
        }
    }

    /// Run the commands of the layout's controls with `commands`, for a layout
    /// that no workbench window hosts.
    pub(crate) fn run_commands_with(&mut self, commands: RunCommand) {
        self.commands = Some(commands);
    }

    /// The running toolbar button and the running control of each controls
    /// member.
    #[cfg(test)]
    pub(crate) fn running_for_test(&self, cx: &App) -> (Option<usize>, Vec<Option<usize>>) {
        let controls = self
            .layout
            .as_ref()
            .map_or_else(Vec::new, |layout| layout.controls_running(cx));
        (self.running, controls)
    }

    pub(crate) fn kind(&self) -> &str {
        &self.view_id
    }

    pub(crate) fn instance_id(&self) -> ViewId {
        self.instance_id
    }

    pub(crate) fn target(&self) -> LayoutTarget {
        self.target.clone()
    }

    /// Replace the layout and the toolbar, each when given. Returns what the
    /// new layout added, which the host binds.
    pub(crate) fn update(
        &mut self,
        spec: Option<GroupSpec>,
        toolbar: Option<Vec<ToolbarButton>>,
        cx: &mut Context<Self>,
    ) -> Option<LayoutChange> {
        let this = cx.weak_entity();
        let unavailable_this = this.clone();
        let run = self.commands.clone().unwrap_or_else(|| {
            RunCommand::new(
                move |window, command, cx| {
                    let view = this.upgrade()?;
                    crate::app::product::run_layout_command(window, view, command, cx)
                },
                move |window, cx| match unavailable_this.upgrade() {
                    Some(view) => {
                        crate::app::product::unavailable_layout_commands(window, &view, cx)
                    }
                    None => Default::default(),
                },
            )
        });
        if let Some(toolbar) = toolbar {
            self.toolbar = toolbar;
        }
        let change = spec.map(|spec| match &mut self.layout {
            Some(layout) => layout.update(spec, &self.window, self.sizing, cx),
            None => {
                let layout = Layout::new(spec, &self.window, self.sizing, run, cx);
                *self.target.0.borrow_mut() = Some(layout.shared());
                let attached = layout.hosted_views();
                self.layout = Some(layout);
                LayoutChange {
                    attached,
                    focus_moved: false,
                }
            }
        });
        if change.is_some() {
            cx.emit(ViewTreeChanged);
        }
        if change.as_ref().is_some_and(|change| change.focus_moved) {
            cx.emit(ViewFocusChanged);
        }
        cx.notify();
        change
    }

    /// Whether replacing the layout with `spec` may show its web views.
    pub(crate) fn places_web_views(&self, spec: &GroupSpec, cx: &App) -> bool {
        spec.places_web_views(self.layout.as_ref(), cx)
    }

    /// Drop the layout, as when the package that described it goes.
    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(mut layout) = self.layout.take() {
            crate::app::view_layout::detach_views(layout.take_hosted(), cx);
        }
        *self.target.0.borrow_mut() = None;
        self.toolbar.clear();
        cx.emit(ViewTreeChanged);
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn toolbar(&self) -> &[ToolbarButton] {
        &self.toolbar
    }

    /// The text of every label of the controls, in layout order.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn control_labels(&self, cx: &App) -> Vec<String> {
        self.layout
            .as_ref()
            .map(|layout| layout.control_labels(cx))
            .unwrap_or_default()
    }

    /// The titles of the layout's first tabs and the index of the one shown.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn tabs(&self, cx: &App) -> Option<(Vec<String>, usize)> {
        self.layout.as_ref()?.tabs(cx)
    }

    /// Every button's label and whether it is disabled, in layout order.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn control_buttons(&self, cx: &App) -> Vec<(String, bool)> {
        self.layout
            .as_ref()
            .map(|layout| layout.control_buttons(cx))
            .unwrap_or_default()
    }

    /// The views of the layout in layout order.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn leaves(&self) -> Vec<crate::app::view_layout::Leaf> {
        self.layout
            .as_ref()
            .map(|layout| layout.leaves().to_vec())
            .unwrap_or_default()
    }

    /// Treat the view with the focus handle `focus` as the layout's focused
    /// one, as it gaining focus in a rendered window does.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_focused_leaf_holding(&self, focus: &FocusHandle, cx: &App) {
        let Some(layout) = &self.layout else {
            return;
        };
        let leaves = layout.leaves();
        if let Some(index) = leaves
            .iter()
            .position(|leaf| leaf.focus_handle(cx) == *focus)
        {
            layout.set_focused_leaf(index);
        }
    }

    /// Make the editor member keyed `key` the layout's focused view and return
    /// its focus handle, or None when no editor has that key.
    pub(crate) fn focus_member(&self, key: &str, cx: &App) -> Option<FocusHandle> {
        let layout = self.layout.as_ref()?;
        let handle = layout.keyed_editor(key, cx)?.read(cx).focus_handle(cx);
        let index = layout
            .leaves()
            .iter()
            .position(|leaf| leaf.focus_handle(cx) == handle)?;
        layout.set_focused_leaf(index);
        Some(handle)
    }

    /// The contributed views the layout holds.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn hosted_views(&self) -> Vec<super::workbench::ExtensionView> {
        self.layout
            .as_ref()
            .map(Layout::hosted_views)
            .unwrap_or_default()
    }
}

impl ViewTree for Entity<LayoutView> {
    fn view_node(&self, cx: &App) -> ViewNode {
        match &self.read(cx).layout {
            Some(layout) => layout.node(self.entity_id(), ViewKind::Composite, cx),
            None => ViewNode::leaf(self.entity_id(), ViewKind::Composite),
        }
    }
}

impl EventEmitter<ViewTreeChanged> for LayoutView {}
impl EventEmitter<ViewFocusChanged> for LayoutView {}

impl Focusable for LayoutView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.layout {
            Some(layout) => layout.focused_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl LayoutView {
    /// The toolbar's buttons for the header of the pane showing this view;
    /// none when it has no toolbar.
    pub(crate) fn header_toolbar(
        entity: &Entity<Self>,
        unavailable: &std::collections::BTreeSet<String>,
        shown: &std::collections::BTreeSet<String>,
        cx: &App,
    ) -> Option<Stateful<Div>> {
        let view = entity.read(cx);
        if view.toolbar.is_empty() {
            return None;
        }
        let entity = entity.clone();
        let items = toolbar_items(
            &view.toolbar,
            "layout-toolbar",
            view.running,
            unavailable,
            shown,
            move |window, index, command, cx| {
                let completion =
                    crate::app::product::run_layout_command(window, entity.clone(), command, cx);
                track_index(
                    entity.downgrade(),
                    index,
                    completion,
                    |this| &mut this.running,
                    cx,
                );
            },
            cx,
        );
        Some(
            div()
                .id("layout-toolbar")
                .flex()
                .flex_row()
                .items_center()
                .gap(super::zoom::rems(super::design_system::toolbar::GAP))
                .children(items),
        )
    }
}

impl Render for LayoutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(layout) = &mut self.layout else {
            return div().size_full().track_focus(&self.focus);
        };
        layout.watch_focus(
            window,
            cx,
            |this: &Self| this.layout.as_ref().expect("the layout being watched"),
            |_, cx| cx.emit(ViewFocusChanged),
        );
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(self.layout.as_ref().expect("checked above").render(cx))
    }
}
