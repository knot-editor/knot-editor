//! Contributed views, the native explorer, workspace roots, and tool-layout memory.

use super::*;
use crate::app::view_tree::{ViewFocusChanged, ViewTreeChanged};
use crate::app::workbench::TabMoveDestination;
#[cfg(any(test, feature = "test-support"))]
use crate::app::workbench::{Slot, ToolFrameId};
use knot_protocol::CommandOutcome;

impl KnotWindow {
    /// Reconcile this window's contributed frames with the application-owned
    /// definitions. Attaching applies remembered placement or registration
    /// defaults once; later host notifications never override a window-local
    /// programmatic hide.
    pub(super) fn sync_contributed_views(&mut self, cx: &mut Context<Self>) {
        let roots = self.workspace_roots();
        let definitions = crate::app::extensions::host::view_definitions_in(&roots, cx);
        let live = definitions
            .iter()
            .map(|definition| definition.id.as_str())
            .collect::<HashSet<_>>();
        let stale = self
            .contributed_views
            .keys()
            .chain(self.contributed_containers.keys())
            .filter(|id| !live.contains(id.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        for id in stale {
            self.detach_contributed_view(&id, cx);
        }
        for definition in definitions {
            if !self.contributed_views.contains_key(&definition.id)
                && !self.contributed_containers.contains_key(&definition.id)
            {
                self.attach_contributed_view(definition, cx);
            }
        }
        self.sync_empty_center_view(cx);
    }

    /// Route what a tree reports: popup focus and the open menu's keys stay
    /// with the window, the rest goes to the extension host.
    fn handle_tree_event(
        &mut self,
        tree: Entity<crate::app::tree_view::TreeView>,
        event: &crate::app::tree_view::TreeViewEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            crate::app::tree_view::TreeViewEvent::ContextMenuOpened => {
                self.menu_tree = Some(tree.downgrade());
                self.set_focus(Focus::Popup, cx);
                return;
            }
            crate::app::tree_view::TreeViewEvent::ContextMenuClosed => {
                self.menu_tree = None;
                self.close_popup_focus(cx);
                return;
            }
            _ => {}
        }
        let event = event.clone();
        cx.defer(move |cx| crate::app::extensions::host::route_tree_event(&event, cx));
        cx.notify();
    }

    /// Replace what a layout tool window shows and return the contributed
    /// views its new layout added.
    pub(crate) fn update_layout_view(
        &mut self,
        view: &Entity<crate::app::layout_view::LayoutView>,
        layout: Option<crate::app::view_layout::GroupSpec>,
        toolbar: Option<Vec<crate::app::view_layout::ToolbarButton>>,
        cx: &mut Context<Self>,
    ) -> Vec<crate::app::workbench::ExtensionView> {
        let change = view.update(cx, |view, cx| view.update(layout, toolbar, cx));
        let Some(change) = change else {
            cx.notify();
            return Vec::new();
        };
        for hosted in &change.attached {
            self.observe_hosted_view(hosted, cx);
        }
        if change.focus_moved && self.focus == Focus::Workbench {
            self.focus_active_surface(cx);
        }
        cx.notify();
        change.attached
    }

    /// Route the events of a contributed view a composite holds, for as long
    /// as the view lives.
    pub(super) fn observe_hosted_view(
        &mut self,
        view: &crate::app::workbench::ExtensionView,
        cx: &mut Context<Self>,
    ) {
        use crate::app::workbench::ExtensionView;
        match view {
            ExtensionView::Tree(tree) => {
                cx.subscribe(tree, |this, tree, event, cx| {
                    this.handle_tree_event(tree, event, cx)
                })
                .detach();
                cx.observe(tree, |_, _, cx| cx.notify()).detach();
            }
            ExtensionView::Layout(layout, _) => cx.observe(layout, |_, _, cx| cx.notify()).detach(),
        }
    }

    pub(super) fn attach_contributed_view(
        &mut self,
        definition: crate::app::extensions::semantics::ViewDefinition,
        cx: &mut Context<Self>,
    ) {
        let window = window_id(cx.entity_id());
        let (content, event, observer) = match definition.content {
            knot_protocol::ViewContentKind::Container => {
                let stored = Self::stored_tool_layout(cx);
                self.workbench.update(cx, |workbench, _| {
                    let previous = workbench.focused_pane_id();
                    let id = workbench.register_container(
                        &definition.id,
                        definition.title.clone(),
                        definition.location,
                    );
                    workbench.set_tool_order(id, definition.order);
                    workbench.set_tool_badge(id, definition.badge);
                    workbench.place_registered_tool(id, stored.as_ref(), definition.visible);
                    if let Some(pane) = previous {
                        workbench.focus_pane(pane);
                    }
                });
                self.contributed_containers
                    .insert(definition.id, definition.new_tab);
                return;
            }
            knot_protocol::ViewContentKind::Tree => {
                let view = cx.new(|cx| {
                    crate::app::tree_view::TreeView::new(definition.id.clone(), window.clone(), cx)
                });
                let event = cx.subscribe(&view, |this, tree, event, cx| {
                    this.handle_tree_event(tree, event, cx)
                });
                let observer = cx.observe(&view, |_, _, cx| cx.notify());
                (
                    crate::app::workbench::ExtensionView::Tree(view),
                    Some(event),
                    observer,
                )
            }
            knot_protocol::ViewContentKind::Layout => {
                let view = self.new_layout_view(definition.id.clone(), cx);
                (view.content, view._event, view._observer)
            }
        };
        if !crate::app::extensions::host::attach_view_instance(
            definition.id.clone(),
            window,
            content.clone(),
            cx,
        ) {
            return;
        }
        let stored = Self::stored_tool_layout(cx);
        let workbench_view = content.clone();
        self.workbench.update(cx, |workbench, _| {
            let previous = workbench.focused_pane_id();
            let id = workbench.register_tool(
                definition.id.clone(),
                definition.title.clone(),
                ToolContent::Extension(workbench_view),
                definition.location,
            );
            workbench.set_tool_order(id, definition.order);
            workbench.set_tool_badge(id, definition.badge);
            workbench.place_registered_tool(id, stored.as_ref(), definition.visible);
            if let Some(pane) = previous {
                workbench.focus_pane(pane);
            }
        });
        let layout_kind = matches!(content, crate::app::workbench::ExtensionView::Layout(..))
            .then(|| definition.id.clone());
        self.contributed_views.insert(
            definition.id,
            ContributedView {
                content,
                _event: event,
                _observer: observer,
            },
        );
        // The host binds the layout once the window is free.
        if let Some(kind) = layout_kind {
            let window = window_id(cx.entity_id());
            cx.defer(move |cx| {
                crate::app::extensions::host::apply_retained_layout(kind, window, cx)
            });
        }
    }

    /// A layout view of the definition `id` in this window, which reports its
    /// tree and focus changes to the extension host.
    fn new_layout_view(&self, id: String, cx: &mut Context<Self>) -> ContributedView {
        let window = window_id(cx.entity_id());
        let view = cx.new(|cx| {
            crate::app::layout_view::LayoutView::new(
                id,
                window,
                crate::app::view_layout::Sizing::Fill,
                cx,
            )
        });
        let target = view.read(cx).target();
        let tree_changed = cx.subscribe(&view, |_, _, _: &ViewTreeChanged, cx| {
            crate::app::extensions::host::application_changed(cx);
        });
        let focus_changed = cx.subscribe(&view, |_, _, _: &ViewFocusChanged, cx| {
            crate::app::extensions::host::application_changed(cx);
        });
        let observer = cx.observe(&view, |_, _, cx| cx.notify());
        ContributedView {
            content: crate::app::workbench::ExtensionView::Layout(view, target),
            _event: Some(Subscription::join(tree_changed, focus_changed)),
            _observer: observer,
        }
    }

    /// Build, replace, or drop this window's empty-center view to match the
    /// one registered. It keeps its state while the registration lives.
    fn sync_empty_center_view(&mut self, cx: &mut Context<Self>) {
        let wanted = crate::app::extensions::host::empty_center_view(cx);
        if self.empty_center.as_ref().map(|(id, _)| id) == wanted.as_ref() {
            return;
        }
        if let Some((_, view)) = self.empty_center.take() {
            crate::app::extensions::host::detach_view_instance(view.instance_id(cx), cx);
        }
        let Some(id) = wanted else { return };
        let mut view = self.new_layout_view(id.clone(), cx);
        // Views a layout brings take focus while the empty center has it.
        let follow = cx.subscribe(view.layout(), |this, _, _: &ViewTreeChanged, cx| {
            if this.focus == Focus::Workbench && this.workbench.read(cx).focused_pane_id().is_none()
            {
                this.follow_focus(cx);
            }
        });
        view._event = Some(match view._event.take() {
            Some(event) => Subscription::join(event, follow),
            None => follow,
        });
        let window = window_id(cx.entity_id());
        if !crate::app::extensions::host::attach_view_instance(
            id.clone(),
            window.clone(),
            view.content.clone(),
            cx,
        ) {
            return;
        }
        self.empty_center = Some((id.clone(), view));
        // The host binds the layout once the window is free.
        cx.defer(move |cx| crate::app::extensions::host::apply_retained_layout(id, window, cx));
        cx.notify();
    }

    /// The layout view the empty center shows, when a package registered one.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn empty_center_layout(
        &self,
    ) -> Option<&Entity<crate::app::layout_view::LayoutView>> {
        self.empty_center.as_ref().map(|(_, view)| view.layout())
    }

    pub(super) fn detach_contributed_view(&mut self, stable_id: &str, cx: &mut Context<Self>) {
        let instance = self.contributed_views.remove(stable_id);
        if instance.is_none() && self.contributed_containers.remove(stable_id).is_none() {
            return;
        }
        let view_id = instance.map(|instance| instance.instance_id(cx));
        self.workbench.update(cx, |workbench, cx| {
            if let Some(frame) = workbench.tool_by_stable_id(stable_id) {
                workbench.unregister_tool(frame, cx);
            }
        });
        if let Some(view_id) = view_id {
            crate::app::extensions::host::detach_view_instance(view_id, cx);
        }
    }

    /// Show or hide a contributed frame without publishing a fresh-window
    /// default. Returns false when this window has no live instance.
    pub(crate) fn set_contributed_view_visible(
        &mut self,
        stable_id: &str,
        visible: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let content = self
            .contributed_views
            .get(stable_id)
            .map(|instance| instance.content.clone());
        if content.is_none() && !self.contributed_containers.contains_key(stable_id) {
            return false;
        }
        let Some(frame) = self.workbench.read(cx).tool_by_stable_id(stable_id) else {
            return false;
        };
        let visible_now = self.workbench.read(cx).tool_visible(frame);
        if visible_now == visible {
            return true;
        }
        if visible {
            let shown = self
                .workbench
                .update(cx, |workbench, _| workbench.show_tool(frame).is_some());
            if let Some(crate::app::workbench::ExtensionView::Tree(tree)) = content {
                tree.update(cx, |tree, cx| tree.refresh_root(cx));
            }
            if !shown {
                self.run_new_tab(frame, cx);
            }
        } else {
            self.workbench.update(cx, |workbench, _| {
                workbench.hide_tool(frame);
            });
        }
        cx.notify();
        true
    }

    /// Paint or clear the dot on a contributed frame's stripe button.
    pub(crate) fn set_contributed_view_badge(
        &mut self,
        stable_id: &str,
        badge: Option<crate::app::workbench::ToolBadge>,
        cx: &mut Context<Self>,
    ) {
        self.workbench.update(cx, |workbench, _| {
            if let Some(frame) = workbench.tool_by_stable_id(stable_id) {
                workbench.set_tool_badge(frame, badge);
            }
        });
        cx.notify();
    }

    /// Show and focus a contributed frame in this window.
    pub(crate) fn focus_contributed_view(
        &mut self,
        stable_id: &str,
        member: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.set_contributed_view_visible(stable_id, true, cx) {
            return false;
        }
        let Some(frame) = self.workbench.read(cx).tool_by_stable_id(stable_id) else {
            return false;
        };
        self.workbench.update(cx, |workbench, _| {
            workbench.show_tool(frame);
        });
        match self
            .contributed_views
            .get(stable_id)
            .map(|instance| instance.content.clone())
        {
            Some(view) => {
                let member = member.and_then(|key| match &view {
                    crate::app::workbench::ExtensionView::Layout(layout, _) => {
                        layout.read(cx).focus_member(key, cx)
                    }
                    _ => None,
                });
                let handle = member.unwrap_or_else(|| view.focus_handle(cx));
                self.focus_view(&handle, cx);
            }
            None => self.focus_active_surface(cx),
        }
        cx.notify();
        true
    }

    /// The tree a contributed view shows in this window, with the window.
    pub(crate) fn contributed_tree(
        &self,
        kind: &str,
    ) -> Option<(Entity<crate::app::tree_view::TreeView>, AnyWindowHandle)> {
        match &self.contributed_views.get(kind)?.content {
            crate::app::workbench::ExtensionView::Tree(tree) => {
                Some((tree.clone(), self.native_window?))
            }
            crate::app::workbench::ExtensionView::Layout(..) => None,
        }
    }

    /// Move a tab to the end of another area's last focused pane. Unavailable
    /// when the tab is already there or may not live in the area.
    /// Moving a tool rehomes it, publishing the fresh-window default as any
    /// explicit move does.
    pub(crate) fn move_tab_to_area(
        &mut self,
        pane: PaneId,
        tab: TabId,
        area: Area,
        cx: &mut Context<Self>,
    ) -> Result<(), CommandOutcome> {
        let source = self
            .capture_tab_relocation(pane, tab, cx)
            .ok_or(CommandOutcome::InvalidTarget)?;
        let destination = TabMoveDestination::Area(area);
        let workbench = self.workbench.read(cx);
        if workbench.pane_area(pane) == Some(area)
            || !workbench
                .tab(pane, tab)
                .is_some_and(|tab| workbench.accepts_tab_move(tab, destination))
        {
            return Err(CommandOutcome::Unavailable);
        }
        let destination = relocate::TabRelocationDestination {
            window: cx.weak_entity(),
            workbench: self.workbench.downgrade(),
            tab: destination,
        };
        match self.relocate_tab_to(&source, &destination, cx) {
            CommandOutcome::Completed => Ok(()),
            outcome => Err(outcome),
        }
    }

    /// Whether the tool window `stable_id` is shown.
    pub(crate) fn shows_tool(&self, stable_id: &str, cx: &App) -> bool {
        let workbench = self.workbench.read(cx);
        workbench
            .tool_by_stable_id(stable_id)
            .is_some_and(|tool| workbench.tool_visible(tool))
    }

    /// The stable IDs of the tool windows shown.
    pub(crate) fn shown_tools(&self, cx: &App) -> std::collections::BTreeSet<String> {
        self.workbench
            .read(cx)
            .tools()
            .iter()
            .filter(|tool| tool.is_shown())
            .map(|tool| tool.stable_id.clone())
            .collect()
    }

    /// Toggle a tool by stable ID: show and focus it, focus it, or hide it
    /// and return to the center (see [`Workbench::toggle_tool`]). Toggling
    /// the explorer registers it first.
    pub(crate) fn toggle_tool(&mut self, stable_id: &str, cx: &mut Context<Self>) {
        let Some(id) = self.workbench.read(cx).tool_by_stable_id(stable_id) else {
            return;
        };
        let shown = self
            .workbench
            .update(cx, |workbench, _| workbench.toggle_tool(id));
        if shown
            && let Some(crate::app::workbench::ExtensionView::Tree(tree)) = self
                .contributed_views
                .get(stable_id)
                .map(|instance| instance.content.clone())
        {
            tree.update(cx, |tree, cx| tree.refresh_root(cx));
        }
        if !shown && self.workbench.read(cx).tool_is_empty(id) {
            self.run_new_tab(id, cx);
        }
        self.publish_tool_layout(cx);
        self.focus_active_surface(cx);
        cx.notify();
    }

    pub(super) fn install_workspace(
        &mut self,
        root: crate::app::resource::ResourceUri,
        cx: &mut Context<Self>,
    ) -> crate::app::workspace::WorkspaceSnapshot {
        self.replace_workspace_roots(vec![root], cx)
    }

    pub(super) fn replace_workspace_roots(
        &mut self,
        roots: Vec<crate::app::resource::ResourceUri>,
        cx: &mut Context<Self>,
    ) -> crate::app::workspace::WorkspaceSnapshot {
        let workspace = self.workspace.replace_roots(roots);
        // The new leases are taken before the old ones drop, so a retained
        // root keeps its index.
        let providers = cx
            .try_global::<super::ApplicationFileSystems>()
            .map(|filesystems| filesystems.0.clone());
        let mut leases = Vec::new();
        if let Some(providers) = &providers {
            for root in workspace.roots() {
                leases.extend(crate::app::file_index::ApplicationFileIndex::lease(
                    cx, providers, &root.uri,
                ));
            }
        }
        self.file_index_leases = leases;
        let roots: Vec<_> = workspace
            .roots()
            .iter()
            .map(|root| root.uri.clone())
            .collect();
        self.set_window_key(None, "workspace.multiRoot", roots.len() > 1, cx);
        self.workbench.update(cx, |workbench, cx| {
            workbench.set_workspace_roots(roots.clone(), cx)
        });
        // A folder configuration whose root the window dropped stops showing
        // its tool windows and closes its composite tabs.
        self.sync_contributed_views(cx);
        let window = window_id(cx.entity_id());
        cx.defer(move |cx| {
            crate::app::extensions::host::close_hidden_composites(&window, &roots, cx)
        });
        self.request_root_trust(cx);
        cx.notify();
        workspace
    }

    /// The last user-customized tool arrangement, or product defaults when no
    /// store is installed. Fresh windows restore from this; live windows never
    /// read it again after creation.
    pub(super) fn stored_tool_layout(
        cx: &App,
    ) -> Option<crate::app::tool_layout::ToolLayoutSnapshot> {
        cx.try_global::<crate::app::tool_layout::ApplicationToolLayout>()
            .map(|store| store.0.current())
    }

    /// Publish this window's live arrangement as the fresh-window default.
    /// Call only for explicit user moves, resizes, and show/hide changes:
    /// restore, activation, and automatic presentation must not publish.
    pub(crate) fn publish_tool_layout(&self, cx: &App) {
        let Some(store) = cx.try_global::<crate::app::tool_layout::ApplicationToolLayout>() else {
            return;
        };
        store
            .0
            .publish(self.workbench.read(cx).tool_layout_snapshot());
    }

    /// Reset this window's tools to product defaults and publish the reset.
    pub(super) fn reset_tool_layout(&mut self, cx: &mut Context<Self>) {
        let defaults = crate::app::tool_layout::ToolLayoutSnapshot::product_default();
        let definitions = crate::app::extensions::host::view_definitions(cx);
        self.workbench.update(cx, |workbench, _| {
            workbench.restore_tool_layout(&defaults);
            for definition in definitions {
                let Some(id) = workbench.tool_by_stable_id(&definition.id) else {
                    continue;
                };
                workbench.reset_tool(
                    id,
                    definition.location,
                    definition.order,
                    definition.visible,
                );
            }
        });
        self.publish_tool_layout(cx);
        self.focus_active_surface(cx);
        cx.notify();
    }

    /// Register a left dock tool for tests of the workbench, standing in for
    /// the contributed explorer, which the knot crate's tests do not load.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn ensure_test_tool(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.test_tool_frame(cx).is_some() {
            return;
        }
        let window = super::window_id(cx.entity_id());
        let tree = cx.new(|cx| crate::app::tree_view::TreeView::new(TEST_TOOL_ID, window, cx));
        let stored = Self::stored_tool_layout(cx);
        self.workbench.update(cx, |workbench, _| {
            let previous = workbench.focused_pane_id();
            let id = workbench.register_tool(
                TEST_TOOL_ID,
                "Test Tool",
                ToolContent::Extension(crate::app::workbench::ExtensionView::Tree(tree)),
                Slot::LeftTop,
            );
            workbench.set_tool_order(id, 0);
            workbench.place_registered_tool(id, stored.as_ref(), true);
            if show {
                workbench.show_tool(id);
            }
            if let Some(pane) = previous {
                workbench.focus_pane(pane);
            }
        });
    }

    /// The tree of the tool `ensure_test_tool` registers.
    #[cfg(test)]
    pub(super) fn test_tool_tree(&self, cx: &App) -> Entity<crate::app::tree_view::TreeView> {
        let frame = self
            .test_tool_frame(cx)
            .expect("the test tool is registered");
        match self.workbench.read(cx).tool_content(frame) {
            Some(ToolContent::Extension(crate::app::workbench::ExtensionView::Tree(tree))) => {
                tree.clone()
            }
            _ => panic!("the test tool shows a tree"),
        }
    }

    /// Open a file the way a click in a tool would: as a preview or a tab,
    /// beside the tool's own tab.
    #[cfg(test)]
    pub(super) fn open_from_test_tool(
        &mut self,
        uri: crate::app::resource::ResourceUri,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        let frame = self
            .test_tool_frame(cx)
            .expect("the test tool is registered");
        let (pane, tab) = self
            .workbench
            .read(cx)
            .tool_tab(frame)
            .expect("the test tool is shown");
        let target = OpenTarget::at(cx.weak_entity(), &self.workbench, pane, tab, cx);
        drop(self.start_open_operation_with(
            OpenRequest::from_uri_for_product(uri),
            target,
            operations::OpenOptions {
                preview,
                ..Default::default()
            },
            cx,
        ));
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn test_tool_frame(&self, cx: &App) -> Option<ToolFrameId> {
        self.workbench.read(cx).tool_by_stable_id(TEST_TOOL_ID)
    }
}

/// While set, every window registers the test tool as it attaches, as a
/// contributed view would.
#[cfg(test)]
pub(crate) struct TestToolInEveryWindow;

#[cfg(test)]
impl gpui::Global for TestToolInEveryWindow {}

/// The stable ID of the tool `ensure_test_tool` registers.
#[cfg(any(test, feature = "test-support"))]
pub(crate) const TEST_TOOL_ID: &str = "test.tool";
