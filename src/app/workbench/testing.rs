//! Controls through which tests drive and observe the workbench.

use super::*;

impl Workbench {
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

    /// Whether a view of the tab's presentation has the focus handle `focus`,
    /// including any view of a layout tool window.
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
}

#[cfg(test)]
impl Workbench {
    /// The view of the focused pane's active terminal tab.
    pub(crate) fn focused_terminal_view(&self) -> Option<&Entity<TerminalView>> {
        self.terminal_view(self.focused_pane()?.active_tab())
    }
}
