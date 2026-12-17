//! A window's workbench: the layout model and the views its tabs present.
//!
//! The layout lives in `knot_model::workbench` and holds only identities.
//! This entity pairs it with the view entity behind each presentation.
//! Transitions that open tabs or end presentations are methods here, which
//! create and drop views; every other transition reaches the layout through
//! `DerefMut` and leaves the views as they are.
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

use gpui::{App, AppContext, Context, Entity, EntityId, FocusHandle, Focusable, Subscription};
use knot_model::workbench as layout;
pub(crate) use knot_model::workbench::{
    Area, Arrangement, BottomDockLayout, CloseConfirmation, CloseRequestOutcome, CompositeViewId,
    DockLocation, DocumentCloseDisposition, DocumentId, PaneId, PresentationId, Slot,
    SplitDirection, SplitEdge, SplitPlacement, StripeClick, Stripes, TabId, TabMoveCapture,
    TabMoveDestination, TabMovePlacement, TabSurfaceId, TerminalSessionId, ToolBadge, ToolFrameId,
    ToolKind, WorkbenchLayout, WorkbenchTab, neighbor,
};

use super::{
    composite_view::{CompositeCommandTarget, CompositeTab, CompositeView},
    editor::{EditorView, EditorViewState},
    layout_view::{LayoutTarget, LayoutView},
    model::Buffer,
    terminal::view::TerminalView,
    tree_view::TreeView,
    view_layout::GroupSpec,
    view_tree::{ViewFocusChanged, ViewNode, ViewTree, ViewTreeChanged},
    web_view::WebView,
};

/// Native content owned by one contributed view instance.
#[derive(Clone)]
pub(crate) enum ExtensionView {
    Tree(Entity<TreeView>),
    /// A layout of views, and what commands act on in it.
    Layout(Entity<LayoutView>, LayoutTarget),
}

impl ExtensionView {
    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Tree(view) => view.read(cx).focus_handle(cx),
            Self::Layout(view, _) => view.read(cx).focus_handle(cx),
        }
    }

    pub(crate) fn kind(&self, cx: &App) -> String {
        match self {
            Self::Tree(view) => view.read(cx).kind().to_owned(),
            Self::Layout(view, _) => view.read(cx).kind().to_owned(),
        }
    }

    pub(crate) fn instance_id(&self, cx: &App) -> knot_protocol::ViewId {
        match self {
            Self::Tree(view) => view.read(cx).instance_id(),
            Self::Layout(view, _) => view.read(cx).instance_id(),
        }
    }

    pub(crate) fn handle_command(
        &self,
        command: &knot_protocol::Command,
        cx: &mut App,
    ) -> super::commands::dispatch::CommandClaim {
        match self {
            Self::Tree(view) => view.update(cx, |view, cx| view.handle_command(command, cx)),
            Self::Layout(..) => super::commands::dispatch::CommandClaim::Declined,
        }
    }

    /// The ID of the selected row of a tree.
    pub(crate) fn selected_tree_item(&self, cx: &App) -> Option<String> {
        match self {
            Self::Tree(view) => view.read(cx).selected_item_id(),
            Self::Layout(..) => None,
        }
    }

    /// The resource of the selected row of a tree.
    pub(crate) fn selected_tree_resource(&self, cx: &App) -> Option<knot_protocol::TreeResource> {
        match self {
            Self::Tree(view) => view.read(cx).selected_resource(),
            Self::Layout(..) => None,
        }
    }

    fn entity_id(&self) -> EntityId {
        match self {
            Self::Tree(view) => view.entity_id(),
            Self::Layout(view, _) => view.entity_id(),
        }
    }
}

/// The native view of a tool.
#[derive(Clone)]
pub(crate) enum ToolContent {
    Extension(ExtensionView),
}

impl ToolContent {
    fn entity_id(&self) -> EntityId {
        match self {
            Self::Extension(view) => view.entity_id(),
        }
    }

    /// The view commands act on, which a layout tool window without views
    /// has none of.
    pub(crate) fn command_view(&self) -> Option<CommandView> {
        match self {
            Self::Extension(ExtensionView::Layout(_, target)) => target.command_view(),
            Self::Extension(view) => Some(CommandView::Extension(view.clone())),
        }
    }
}

#[derive(Clone)]
pub(crate) enum CommandView {
    Editor(Entity<EditorView>),
    Terminal(Entity<TerminalView>),
    Web(Entity<WebView>),
    Extension(ExtensionView),
    /// A row of controls of a layout, one of whose items has focus.
    Controls(Entity<super::view_controls::ControlsView>),
}

impl CommandView {
    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Editor(view) => view.focus_handle(cx),
            Self::Terminal(view) => view.focus_handle(cx),
            Self::Web(view) => view.focus_handle(cx),
            Self::Extension(view) => view.focus_handle(cx),
            Self::Controls(view) => view.focus_handle(cx),
        }
    }
}

/// The view behind one presentation.
enum PresentationView {
    Editor(Entity<EditorView>),
    Terminal(Entity<TerminalView>),
    /// A composite view and the editor commands act on.
    /// Its subscriptions report tree and focus changes to the application
    /// observer.
    Composite(
        Entity<CompositeView>,
        CompositeCommandTarget,
        #[allow(dead_code)] (Subscription, Subscription),
    ),
    Tool(ToolContent),
}

/// One tab of a restored arrangement, materialized by its kind's step.
pub(crate) enum ArrangedTab {
    Document {
        document: DocumentId,
        model: Entity<Buffer>,
        view: EditorViewState,
    },
    Terminal(TerminalSessionId, Option<Entity<TerminalView>>),
}

impl ArrangedTab {
    /// The tab's surface, and how to create its view. A tool presents the
    /// view it was registered with.
    fn split(self) -> (TabSurfaceId, Option<ArrangedView>) {
        match self {
            Self::Document {
                document,
                model,
                view,
            } => (
                TabSurfaceId::Document(document),
                Some(ArrangedView::Editor(model, view)),
            ),
            Self::Terminal(session, view) => (
                TabSurfaceId::Terminal(session),
                view.map(ArrangedView::Terminal),
            ),
        }
    }
}

enum ArrangedView {
    Editor(Entity<Buffer>, EditorViewState),
    Terminal(Entity<TerminalView>),
}

impl ArrangedView {
    fn create(self, cx: &mut Context<Workbench>) -> PresentationView {
        match self {
            Self::Editor(model, state) => PresentationView::Editor(cx.new(|cx| {
                let editor = EditorView::new(model, cx);
                editor
                    .editor()
                    .update(cx, |editor, cx| editor.restore_view_state(state, cx));
                editor
            })),
            Self::Terminal(view) => PresentationView::Terminal(view),
        }
    }
}

pub(crate) struct Workbench {
    layout: layout::Workbench,
    views: HashMap<PresentationId, PresentationView>,
    /// The window's workspace roots, which its editors' breadcrumb strips
    /// are relative to.
    workspace_roots: Vec<super::resource::ResourceUri>,
}

impl Deref for Workbench {
    type Target = layout::Workbench;

    fn deref(&self) -> &Self::Target {
        &self.layout
    }
}

impl DerefMut for Workbench {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.layout
    }
}

impl Workbench {
    pub(crate) fn empty() -> Self {
        Self {
            layout: layout::Workbench::empty(),
            views: HashMap::new(),
            workspace_roots: Vec::new(),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn new_for_document(
        document_id: DocumentId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut workbench = Self {
            layout: layout::Workbench::new_for_document(document_id),
            views: HashMap::new(),
            workspace_roots: Vec::new(),
        };
        let tab = workbench
            .focused_pane()
            .unwrap()
            .active_tab()
            .presentation();
        workbench.attach_editor(tab, model, cx);
        workbench
    }

    #[cfg(test)]
    pub(crate) fn new(document: &super::documents::Document, cx: &mut Context<Self>) -> Self {
        Self::new_for_document(document.id(), document.model().clone(), cx)
    }

    /// The editor a document tab presents.
    pub(crate) fn editor(&self, tab: &WorkbenchTab) -> Option<&Entity<EditorView>> {
        match self.views.get(&tab.presentation())? {
            PresentationView::Editor(editor) => Some(editor),
            PresentationView::Terminal(_)
            | PresentationView::Composite(..)
            | PresentationView::Tool(_) => None,
        }
    }

    /// How many tabs not showing `document` itself have an editor of it in a
    /// popover, which count as views of it beside the tabs that show it.
    pub(crate) fn popover_view_count(&self, document: DocumentId, cx: &App) -> usize {
        let Some(model) = cx
            .global::<super::documents::ApplicationDocuments>()
            .0
            .read(cx)
            .get(document)
            .map(|document| document.model().clone())
        else {
            return 0;
        };
        self.layout
            .tabs()
            .filter(|tab| !self.layout.shown_documents(tab).contains(&document))
            .filter_map(|tab| self.view_node(tab, cx))
            .filter(|root| {
                root.popover_editors()
                    .iter()
                    .any(|editor| *editor.read(cx).model() == model)
            })
            .count()
    }

    /// The view that has focus within a tab's views.
    pub(crate) fn focused_leaf(&self, tab: &WorkbenchTab, cx: &App) -> Option<EntityId> {
        Some(self.view_node(tab, cx)?.focused_leaf().id)
    }

    /// The tree of views a tab presents.
    pub(crate) fn view_node(&self, tab: &WorkbenchTab, cx: &App) -> Option<ViewNode> {
        Some(match self.views.get(&tab.presentation())? {
            PresentationView::Editor(editor) => editor.view_node(cx),
            PresentationView::Terminal(view) => view.view_node(cx),
            PresentationView::Composite(view, ..) => view.view_node(cx),
            PresentationView::Tool(ToolContent::Extension(view)) => view.view_node(cx),
        })
    }

    /// The view attached to a terminal tab, if any.
    pub(crate) fn terminal_view(&self, tab: &WorkbenchTab) -> Option<&Entity<TerminalView>> {
        match self.views.get(&tab.presentation())? {
            PresentationView::Terminal(view) => Some(view),
            PresentationView::Editor(_)
            | PresentationView::Composite(..)
            | PresentationView::Tool(_) => None,
        }
    }

    /// The view a composite tab presents.
    pub(crate) fn composite_view(&self, tab: &WorkbenchTab) -> Option<&Entity<CompositeView>> {
        match self.views.get(&tab.presentation())? {
            PresentationView::Composite(view, ..) => Some(view),
            _ => None,
        }
    }

    /// The editor of the focused pane's active tab.
    pub(crate) fn focused_editor(&self) -> Option<&Entity<EditorView>> {
        self.editor(self.focused_pane()?.active_tab())
    }

    /// The view of the focused pane's active terminal tab.
    #[cfg(test)]
    pub(crate) fn focused_terminal_view(&self) -> Option<&Entity<TerminalView>> {
        self.terminal_view(self.focused_pane()?.active_tab())
    }

    pub(crate) fn focused_command_view(&self) -> Option<CommandView> {
        self.command_view(self.focused_pane()?.active_tab())
    }

    /// The views and focus of the layout the focused tab shows, if it shows
    /// one.
    pub(crate) fn focused_layout(&self) -> Option<std::rc::Rc<crate::app::view_layout::Shared>> {
        match self
            .views
            .get(&self.focused_pane()?.active_tab().presentation())?
        {
            PresentationView::Composite(_, target, _) => Some(target.shared()),
            PresentationView::Tool(ToolContent::Extension(ExtensionView::Layout(_, target))) => {
                target.shared()
            }
            _ => None,
        }
    }

    pub(crate) fn tool_content(&self, id: ToolFrameId) -> Option<&ToolContent> {
        match self.views.get(&self.tool(id)?.presentation)? {
            PresentationView::Tool(content) => Some(content),
            PresentationView::Editor(_)
            | PresentationView::Terminal(_)
            | PresentationView::Composite(..) => None,
        }
    }

    pub(crate) fn command_view(&self, tab: &WorkbenchTab) -> Option<CommandView> {
        Some(match self.views.get(&tab.presentation())? {
            PresentationView::Editor(editor) => CommandView::Editor(editor.clone()),
            PresentationView::Terminal(view) => CommandView::Terminal(view.clone()),
            PresentationView::Composite(_, target, _) => target.command_view(),
            PresentationView::Tool(content) => return content.command_view(),
        })
    }

    /// Whether a view of the tab's presentation has the focus handle `focus`,
    /// including any view of a layout tool window.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn tab_holds(&self, tab: &WorkbenchTab, focus: &FocusHandle, cx: &App) -> bool {
        if let Some(PresentationView::Tool(ToolContent::Extension(ExtensionView::Layout(
            view,
            _,
        )))) = self.views.get(&tab.presentation())
        {
            return view
                .read(cx)
                .leaves()
                .iter()
                .any(|leaf| leaf.focus_handle(cx) == *focus);
        }
        self.command_view(tab)
            .is_some_and(|view| view.focus_handle(cx) == *focus)
    }

    /// The tool whose view is `content`.
    pub(crate) fn tool_presenting(&self, content: EntityId) -> Option<ToolFrameId> {
        self.tools().iter().map(|tool| tool.id).find(|id| {
            self.tool_content(*id)
                .is_some_and(|tool| tool.entity_id() == content)
        })
    }

    fn presentation_of(&self, pane: PaneId, tab: TabId) -> PresentationId {
        self.tab(pane, tab)
            .expect("the layout just reported this tab")
            .presentation()
    }

    fn attach_editor(
        &mut self,
        presentation: PresentationId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) {
        let editor = cx.new(|cx| EditorView::new(model, cx));
        self.show_breadcrumbs(&editor, cx);
        self.views
            .insert(presentation, PresentationView::Editor(editor));
    }

    /// Attach the editor of a tab an ordinary open creates, placed where the
    /// file's last editor left off.
    fn attach_opened_editor(
        &mut self,
        presentation: PresentationId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) {
        self.attach_editor(presentation, model, cx);
        if let Some(PresentationView::Editor(editor)) = self.views.get(&presentation) {
            super::view_state_memory::apply(editor, cx);
        }
    }

    /// Remember the view state of every editor tab, as the workbench goes
    /// away.
    pub(crate) fn record_view_states(&self, cx: &App) {
        for view in self.views.values() {
            if let PresentationView::Editor(editor) = view {
                super::view_state_memory::record(editor, cx);
            }
        }
    }

    fn show_breadcrumbs(&self, editor: &Entity<EditorView>, cx: &mut Context<Self>) {
        let roots = self.workspace_roots.clone();
        editor.update(cx, |editor, cx| editor.set_workspace_roots(roots, cx));
    }

    /// Make the editors' breadcrumb strips relative to the window's `roots`.
    pub(crate) fn set_workspace_roots(
        &mut self,
        roots: Vec<super::resource::ResourceUri>,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_roots == roots {
            return;
        }
        self.workspace_roots = roots;
        let editors: Vec<_> = self
            .views
            .values()
            .filter_map(|view| match view {
                PresentationView::Editor(editor) => Some(editor.clone()),
                _ => None,
            })
            .collect();
        for editor in editors {
            self.show_breadcrumbs(&editor, cx);
        }
    }

    /// Drop the views whose presentation no tab or tool still shows,
    /// remembering the view state of the editors among them.
    fn drop_ended_views(&mut self, cx: &App) {
        let layout = &self.layout;
        self.views.retain(|presentation, view| {
            let shown = layout.tabs().any(|tab| tab.presentation() == *presentation)
                || layout
                    .tools()
                    .iter()
                    .any(|tool| tool.presentation == *presentation);
            if !shown && let PresentationView::Editor(editor) = view {
                super::view_state_memory::record(editor, cx);
            }
            shown
        });
    }

    pub(crate) fn open_tab_for_document(
        &mut self,
        pane_id: PaneId,
        document_id: DocumentId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let tab = self.layout.open_tab_for_document(pane_id, document_id)?;
        self.attach_opened_editor(self.presentation_of(pane_id, tab), model, cx);
        Some(tab)
    }

    pub(crate) fn open_document_in_center(
        &mut self,
        document: DocumentId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> (PaneId, TabId) {
        let (pane, tab) = self.layout.open_document_in_center(document);
        self.attach_opened_editor(self.presentation_of(pane, tab), model, cx);
        (pane, tab)
    }

    /// Open a document as a pane's preview tab; see
    /// [`layout::Workbench::open_preview_for_document`].
    pub(crate) fn open_preview_for_document(
        &mut self,
        pane_id: PaneId,
        document_id: DocumentId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> Option<(PaneId, TabId, Option<TabSurfaceId>)> {
        let opened = self
            .layout
            .open_preview_for_document(pane_id, document_id)?;
        self.attach_opened_editor(self.presentation_of(opened.0, opened.1), model, cx);
        self.drop_ended_views(cx);
        Some(opened)
    }

    /// Open a document as the center's preview tab; see
    /// [`layout::Workbench::open_preview_in_center`].
    pub(crate) fn open_preview_in_center(
        &mut self,
        document_id: DocumentId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> (PaneId, TabId, Option<TabSurfaceId>) {
        let opened = self.layout.open_preview_in_center(document_id);
        self.attach_opened_editor(self.presentation_of(opened.0, opened.1), model, cx);
        self.drop_ended_views(cx);
        opened
    }

    pub(crate) fn replace_tab_document(
        &mut self,
        pane_id: PaneId,
        tab_id: TabId,
        document_id: DocumentId,
        model: Entity<Buffer>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .layout
            .replace_tab_document(pane_id, tab_id, document_id)
        {
            return false;
        }
        self.attach_opened_editor(self.presentation_of(pane_id, tab_id), model, cx);
        self.drop_ended_views(cx);
        true
    }

    pub(crate) fn open_terminal_tab(
        &mut self,
        pane_id: PaneId,
        session_id: TerminalSessionId,
        view: Entity<TerminalView>,
    ) -> Option<TabId> {
        let tab = self.layout.open_terminal_tab(pane_id, session_id)?;
        self.views.insert(
            self.presentation_of(pane_id, tab),
            PresentationView::Terminal(view),
        );
        Some(tab)
    }

    pub(crate) fn open_terminal_in_center(
        &mut self,
        session: TerminalSessionId,
        view: Entity<TerminalView>,
    ) -> Option<(PaneId, TabId)> {
        let (pane, tab) = self.layout.open_terminal_in_center(session)?;
        self.views.insert(
            self.presentation_of(pane, tab),
            PresentationView::Terminal(view),
        );
        Some((pane, tab))
    }

    /// Open a terminal in a container tool window's last focused pane,
    /// creating its first pane when it has none, and show the window.
    pub(crate) fn open_terminal_in_tool(
        &mut self,
        tool: ToolFrameId,
        session: TerminalSessionId,
        view: Entity<TerminalView>,
    ) -> Option<(PaneId, TabId)> {
        let (pane, tab) = self.layout.open_terminal_in_tool(tool, session)?;
        self.views.insert(
            self.presentation_of(pane, tab),
            PresentationView::Terminal(view),
        );
        Some((pane, tab))
    }

    /// Split one captured pane and show its active document in a fresh view.
    pub(crate) fn split_pane(
        &mut self,
        pane_id: PaneId,
        direction: SplitDirection,
        placement: SplitPlacement,
        cx: &mut Context<Self>,
    ) -> Option<PaneId> {
        let active = self.pane(pane_id)?.active_tab();
        let model = self.editor(active)?.read(cx).model().clone();
        let pane = self.layout.split_pane(pane_id, direction, placement)?;
        let presentation = self.pane(pane).unwrap().active_tab().presentation();
        self.attach_editor(presentation, model, cx);
        Some(pane)
    }

    /// Split a captured pane, giving a terminal's split the independent
    /// session `new_session_id` and its view.
    pub(crate) fn split_pane_with_terminal(
        &mut self,
        pane_id: PaneId,
        direction: SplitDirection,
        placement: SplitPlacement,
        new_session_id: TerminalSessionId,
        view: Entity<TerminalView>,
        cx: &mut Context<Self>,
    ) -> Option<PaneId> {
        if self.pane(pane_id)?.active_tab().document_id().is_some() {
            return self.split_pane(pane_id, direction, placement, cx);
        }
        let pane =
            self.layout
                .split_pane_with_terminal(pane_id, direction, placement, new_session_id)?;
        let presentation = self.pane(pane).unwrap().active_tab().presentation();
        self.views
            .insert(presentation, PresentationView::Terminal(view));
        Some(pane)
    }

    /// Open a composite view in the center, in the pane right of `beside`
    /// when given, and return its tab and the surface it replaced when it
    /// is a preview.
    pub(crate) fn open_composite_in_center(
        &mut self,
        tab: CompositeTab,
        layout: GroupSpec,
        preview: bool,
        beside: Option<PaneId>,
        window: &str,
        cx: &mut Context<Self>,
    ) -> (PaneId, TabId, Option<TabSurfaceId>) {
        let id = super::composite_view::allocate_composite_id();
        let (pane, tab_id, replaced) = if let Some(pane) = beside {
            self.layout
                .open_composite_beside(id, pane)
                .map(|(pane, tab)| (pane, tab, None))
        } else if preview {
            self.layout.open_preview_composite_in_center(id)
        } else {
            self.layout
                .open_composite_in_center(id)
                .map(|(pane, tab)| (pane, tab, None))
        }
        .expect("a new composite view has a fresh identity");
        self.layout.set_composite_documents(id, layout.documents());
        let view = cx.new(|cx| CompositeView::new(tab, layout, window, cx));
        let target = view.read(cx).command_target();
        let subscriptions = (
            cx.subscribe(&view, |_, _, _: &ViewTreeChanged, cx| {
                super::extensions::host::application_changed(cx);
            }),
            cx.subscribe(&view, |_, _, _: &ViewFocusChanged, cx| {
                super::extensions::host::application_changed(cx);
                // The window follows which editor has focus.
                cx.notify();
            }),
        );
        self.views.insert(
            self.presentation_of(pane, tab_id),
            PresentationView::Composite(view, target, subscriptions),
        );
        self.drop_ended_views(cx);
        (pane, tab_id, replaced)
    }

    /// Replace the layout of the composite view in `pane`'s tab `tab`.
    pub(crate) fn update_composite_layout(
        &mut self,
        pane: PaneId,
        tab: TabId,
        layout: GroupSpec,
        window: &str,
        cx: &mut Context<Self>,
    ) -> Option<super::view_layout::LayoutChange> {
        let tab = self.tab(pane, tab)?;
        let TabSurfaceId::Composite(id) = tab.surface_id() else {
            return None;
        };
        let view = self.composite_view(tab)?.clone();
        self.layout.set_composite_documents(id, layout.documents());
        Some(view.update(cx, |view, cx| view.update_layout(layout, window, cx)))
    }

    pub(crate) fn request_close_composite_tab(
        &mut self,
        pane_id: PaneId,
        tab_id: TabId,
        composite: CompositeViewId,
        cx: &App,
    ) -> Option<layout::CloseTransition> {
        let transition = self
            .layout
            .request_close_composite_tab(pane_id, tab_id, composite);
        self.drop_ended_views(cx);
        transition
    }

    /// Define a tool presenting `content`, or return the tool that already
    /// presents it.
    pub(crate) fn register_tool(
        &mut self,
        stable_id: impl Into<String>,
        title: impl Into<String>,
        content: ToolContent,
        slot: Slot,
    ) -> ToolFrameId {
        if let Some(id) = self.tool_presenting(content.entity_id()) {
            return id;
        }
        let id = self
            .layout
            .register_tool(stable_id, title, slot, ToolKind::Fixed);
        let presentation = self.tool(id).unwrap().presentation;
        self.views
            .insert(presentation, PresentationView::Tool(content));
        id
    }

    /// Define a container tool window that holds the tabs opened into it, or
    /// return the one already registered under `stable_id`.
    pub(crate) fn register_container(
        &mut self,
        stable_id: &str,
        title: impl Into<String>,
        slot: Slot,
    ) -> ToolFrameId {
        match self.layout.tool_by_stable_id(stable_id) {
            Some(id) => id,
            None => self
                .layout
                .register_tool(stable_id, title, slot, ToolKind::Container),
        }
    }

    pub(crate) fn unregister_tool(&mut self, id: ToolFrameId, cx: &App) {
        self.layout.unregister_tool(id);
        self.drop_ended_views(cx);
    }

    pub(crate) fn remove_document_tabs(&mut self, cx: &App) -> Vec<DocumentId> {
        let removed = self.layout.remove_document_tabs();
        self.drop_ended_views(cx);
        removed
    }

    pub(crate) fn request_close_tab(
        &mut self,
        pane_id: PaneId,
        tab_id: TabId,
        document_id: DocumentId,
        document_is_dirty: bool,
        open_view_count: usize,
        cx: &App,
    ) -> Option<CloseRequestOutcome> {
        let outcome = self.layout.request_close_tab(
            pane_id,
            tab_id,
            document_id,
            document_is_dirty,
            open_view_count,
        );
        self.drop_ended_views(cx);
        outcome
    }

    pub(crate) fn request_close_terminal_tab(
        &mut self,
        pane_id: PaneId,
        tab_id: TabId,
        session_id: TerminalSessionId,
        cx: &App,
    ) -> Option<layout::CloseTransition> {
        let transition = self
            .layout
            .request_close_terminal_tab(pane_id, tab_id, session_id);
        self.drop_ended_views(cx);
        transition
    }

    pub(crate) fn resolve_pending_close(
        &mut self,
        pending: layout::PendingClose,
        confirmation: CloseConfirmation,
        open_view_count: usize,
        cx: &App,
    ) -> Option<layout::CloseTransition> {
        let transition = self
            .layout
            .resolve_pending_close(pending, confirmation, open_view_count);
        self.drop_ended_views(cx);
        transition
    }

    /// Move a document or terminal tab into `destination` with its view. A
    /// terminal's view passes through `handoff`, which returns the view the
    /// destination attaches.
    pub(crate) fn transfer_tab_to(
        &mut self,
        destination: &mut Workbench,
        source: TabMoveCapture,
        target: TabMoveDestination,
        handoff: impl FnOnce(Entity<TerminalView>) -> Entity<TerminalView>,
    ) -> Option<layout::TabMoveTransition> {
        let moved = self
            .layout
            .transfer_tab_to(&mut destination.layout, source, target)?;
        let arrived =
            destination.presentation_of(moved.destination.pane_id, moved.destination.tab_id);
        let view = match self.views.remove(&source.presentation) {
            Some(PresentationView::Terminal(view)) => {
                Some(PresentationView::Terminal(handoff(view)))
            }
            view => view,
        };
        if let Some(view) = view {
            destination.views.insert(arrived, view);
        }
        if let TabSurfaceId::Composite(composite) = source.tab.surface {
            destination.layout.set_composite_documents(
                composite,
                self.layout.composite_documents(composite).to_vec(),
            );
        }
        Some(moved)
    }

    /// Install one restored tab; see [`layout::Workbench::insert_arranged`].
    pub(crate) fn insert_arranged(
        &mut self,
        pane: PaneId,
        index: usize,
        tab: ArrangedTab,
        pinned: bool,
        cx: &mut Context<Self>,
    ) -> (PaneId, TabId) {
        let (surface, view) = tab.split();
        let (pane, tab) = self.layout.insert_arranged(pane, index, surface, pinned);
        if let Some(view) = view {
            let view = view.create(cx);
            if let PresentationView::Editor(editor) = &view {
                self.show_breadcrumbs(editor, cx);
            }
            self.views.insert(self.presentation_of(pane, tab), view);
        }
        (pane, tab)
    }

    /// Replace every tab with a restored arrangement, each document tab in
    /// its own view with its restored state; see
    /// [`layout::Workbench::arrange`].
    pub(crate) fn arrange(
        &mut self,
        arrangement: Arrangement<ArrangedTab>,
        cx: &mut Context<Self>,
    ) {
        let installed = self
            .layout
            .arrange(arrangement.map(&mut ArrangedTab::split));
        self.drop_ended_views(cx);
        for (presentation, view) in installed {
            if let Some(view) = view {
                let view = view.create(cx);
                if let PresentationView::Editor(editor) = &view {
                    self.show_breadcrumbs(editor, cx);
                }
                self.views.insert(presentation, view);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::settle;
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::app::documents::DocumentCollection;
    use crate::app::model::BufferModel;

    #[gpui::test]
    fn tabs_and_splits_own_distinct_views_of_one_model(cx: &mut TestAppContext) {
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\ntwo\nthree")));
        let mut documents = DocumentCollection::new();
        let document = cx.update(|cx| documents.create_untitled("Shared", model.clone(), cx));
        let workbench = cx.new(|cx| Workbench::new(documents.get(document).unwrap(), cx));

        workbench.update(cx, |workbench, cx| {
            let first_pane = workbench.focused_pane_id().unwrap();
            let active_editor = |workbench: &Workbench, pane| {
                workbench
                    .editor(workbench.pane(pane).unwrap().active_tab())
                    .unwrap()
                    .clone()
            };
            let first_editor = active_editor(workbench, first_pane);
            workbench
                .open_tab_for_document(first_pane, document, model.clone(), cx)
                .unwrap();
            let second_editor = active_editor(workbench, first_pane);
            let split_pane = workbench
                .split_pane(
                    first_pane,
                    SplitDirection::Vertical,
                    SplitPlacement::After,
                    cx,
                )
                .unwrap();
            let third_editor = active_editor(workbench, split_pane);

            assert_ne!(first_editor, second_editor);
            assert_ne!(second_editor, third_editor);
            assert_eq!(first_editor.read(cx).model(), &model);
            assert_eq!(second_editor.read(cx).model(), &model);
            assert_eq!(third_editor.read(cx).model(), &model);

            let state = |caret, scroll_x| EditorViewState {
                anchor: caret,
                caret,
                top: 0,
                scroll_x,
                folds: Vec::new(),
            };
            for (editor, state) in [
                (&first_editor, state(1, 10.)),
                (&second_editor, state(4, 20.)),
                (&third_editor, state(9, 30.)),
            ] {
                editor.update(cx, |editor, cx| {
                    editor
                        .editor()
                        .clone()
                        .update(cx, |editor, cx| editor.restore_view_state(state, cx))
                });
            }
            let view_state = |editor: &Entity<EditorView>, cx: &App| {
                editor.read(cx).editor().read(cx).view_state(cx)
            };
            assert_eq!(view_state(&first_editor, cx), state(1, 10.));
            assert_eq!(view_state(&second_editor, cx), state(4, 20.));
            assert_eq!(view_state(&third_editor, cx), state(9, 30.));
        });
    }

    #[gpui::test]
    fn closing_or_replacing_a_tab_drops_its_view_and_keeps_the_document(cx: &mut TestAppContext) {
        let first_model = cx.new(|_| Buffer::new(BufferModel::from_text("first")));
        let second_model = cx.new(|_| Buffer::new(BufferModel::from_text("second")));
        let second_model_weak = second_model.downgrade();
        let mut documents = DocumentCollection::new();
        let first = cx.update(|cx| documents.create_untitled("First", first_model.clone(), cx));
        let second = cx.update(|cx| documents.create_untitled("Second", second_model.clone(), cx));
        drop(second_model);
        let workbench = cx.new(|cx| Workbench::new(documents.get(first).unwrap(), cx));

        let (closed, replaced) = workbench.update(cx, |workbench, cx| {
            let pane = workbench.focused_pane_id().unwrap();
            let first_tab = workbench.focused_pane().unwrap().active_tab_id();
            let replaced = workbench
                .editor(workbench.focused_pane().unwrap().active_tab())
                .unwrap()
                .downgrade();
            let model = documents.get(second).unwrap().model().clone();
            let second_tab = workbench
                .open_tab_for_document(pane, second, model, cx)
                .unwrap();
            let closed = workbench
                .editor(workbench.tab(pane, second_tab).unwrap())
                .unwrap()
                .downgrade();
            let outcome = workbench
                .request_close_tab(pane, second_tab, second, false, 1, cx)
                .unwrap();
            assert!(matches!(outcome, CloseRequestOutcome::Closed(_)));
            assert_eq!(workbench.focused_pane().unwrap().active_tab_id(), first_tab);

            assert!(workbench.replace_tab_document(
                pane,
                first_tab,
                first,
                first_model.clone(),
                cx
            ));
            (closed, replaced)
        });
        settle(cx);
        assert!(closed.upgrade().is_none());
        assert!(replaced.upgrade().is_none());
        workbench.read_with(cx, |workbench, _| {
            let tab = workbench.focused_pane().unwrap().active_tab();
            assert!(workbench.editor(tab).is_some());
        });
        assert!(second_model_weak.upgrade().is_some());
        assert!(cx.update(|cx| documents.remove(second, cx)));
        assert!(second_model_weak.upgrade().is_none());
    }

    #[gpui::test]
    fn unregistering_a_tool_drops_its_view_but_hiding_keeps_it(cx: &mut TestAppContext) {
        let workbench = cx.new(|_| Workbench::empty());
        let tree = cx.new(|cx| crate::app::tree_view::TreeView::new("example.tool", "1", cx));
        let weak = tree.downgrade();
        workbench.update(cx, |workbench, cx| {
            let id = workbench.register_tool(
                "example.tool",
                "Tool",
                ToolContent::Extension(ExtensionView::Tree(tree.clone())),
                Slot::LeftTop,
            );
            let again = workbench.register_tool(
                "example.tool",
                "Tool",
                ToolContent::Extension(ExtensionView::Tree(tree)),
                Slot::LeftTop,
            );
            assert_eq!(again, id);
            workbench.show_tool(id).unwrap();
            assert!(workbench.hide_tool(id));
            assert!(workbench.tool_content(id).is_some());
            workbench.unregister_tool(id, cx);
            assert!(workbench.tool_content(id).is_none());
        });
        settle(cx);
        assert!(weak.upgrade().is_none());
    }
}
