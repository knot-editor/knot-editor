//! Controls through which tests drive and observe the product window.

use super::*;

impl ContributedView {
    pub(super) fn tree(&self) -> &Entity<crate::app::tree_view::TreeView> {
        match &self.content {
            crate::app::workbench::ExtensionView::Tree(view) => view,
            crate::app::workbench::ExtensionView::Layout(..) => {
                panic!("contributed view is not a tree")
            }
        }
    }
}

impl KnotWindow {
    pub(super) fn new_tab(&mut self, cx: &mut Context<Self>) {
        let pane = self.workbench.read(cx).focused_pane_id();
        self.new_document_in_pane(pane, cx);
    }
}

#[cfg(test)]
impl KnotWindow {
    pub(super) fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        let origin = self.capture_command_target(cx);
        self.open_command_palette_from(origin, cx);
    }

    /// Present a lifecycle-authorized picker, or reject when another extension
    /// interaction already owns this window.
    pub(crate) fn begin_picker(
        &mut self,
        owner: TransientOwner,
        title: String,
        items: Vec<knot_protocol::PickerItem>,
        highlights: Option<tokio::sync::watch::Sender<PickerHighlight>>,
        cx: &mut Context<Self>,
    ) -> Result<tokio::sync::oneshot::Receiver<TransientOutcome>, TransientError> {
        self.begin_owned_picker(Some(owner), title, items, highlights, cx)
    }

    /// Opens a focused terminal starting in `directory`, or the home
    /// directory. In a container tool window it opens beside the terminal in
    /// `pane` when that is in the container, else in its last focused pane; in
    /// the center, beside `pane` or in the center pane.
    pub(super) fn new_terminal_in_pane(
        &mut self,
        pane: Option<PaneId>,
        location: &operations::TerminalLocation,
        directory: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<OpenTarget> {
        self.new_terminal_running_in_pane(pane, location, directory, None, cx)
    }

    pub(super) fn split(&mut self, direction: SplitDirection, cx: &mut Context<Self>) {
        let Some(pane) = self.workbench.read(cx).focused_pane_id() else {
            return;
        };
        let _ = self.split_pane(pane, direction, SplitPlacement::After, cx);
    }
}

pub(super) fn create_untitled_document(
    documents: &Entity<DocumentCollection>,
    cx: &mut App,
) -> DocumentId {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    documents.update(cx, |documents, cx| {
        documents.create_untitled("Untitled", model, cx)
    })
}
