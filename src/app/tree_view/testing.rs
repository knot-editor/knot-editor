//! Controls through which tests drive and observe a tree view.

use super::*;

impl TreeView {
    pub(crate) fn selected_label(&self) -> Option<String> {
        Some(self.state.item(self.state.lead()?)?.label.text.clone())
    }

    pub(crate) fn activate_row_for_test(&mut self, id: &str, cx: &mut Context<Self>) {
        self.activate(id, TreeGesture::Click, cx);
    }

    /// Activate row `id` with the gesture named as the API names it.
    pub(crate) fn activate_row_as_for_test(
        &mut self,
        id: &str,
        gesture: &str,
        cx: &mut Context<Self>,
    ) {
        let gesture = [
            TreeGesture::Click,
            TreeGesture::DoubleClick,
            TreeGesture::MiddleClick,
            TreeGesture::RightClick,
            TreeGesture::Enter,
        ]
        .into_iter()
        .find(|candidate| candidate.name() == gesture)
        .expect("a known gesture");
        self.activate(id, gesture, cx);
    }

    /// The ID of the first visible row labelled `label`.
    pub(crate) fn row_id_for_test(&self, label: &str) -> Option<String> {
        self.state
            .rows()
            .items()
            .find(|(_, item)| item.label.text == label)
            .map(|(_, item)| item.id.clone())
    }

    pub(crate) fn muted_for_test(&self, id: &str) -> bool {
        self.state.item(id).is_some_and(|item| item.muted)
    }

    /// The ID of the selected row.
    pub(crate) fn selected_id_for_test(&self) -> Option<String> {
        self.state.lead().map(str::to_owned)
    }

    pub(crate) fn root_generation(&self) -> u64 {
        self.state.generation(None)
    }

    pub(crate) fn visible_labels(&self) -> Vec<String> {
        self.state
            .rows()
            .items()
            .map(|(_, item)| item.label.text.clone())
            .collect()
    }

    pub(crate) fn context_menu_rows_for_test(&self, cx: &App) -> Vec<String> {
        self.context_menu
            .as_ref()
            .map(|menu| menu.rows_for_test(cx))
            .unwrap_or_default()
    }

    pub(crate) fn context_menu_for_test(&self) -> Option<&crate::app::popup_menu::PopupMenu> {
        self.context_menu.as_ref()
    }

    pub(crate) fn actions_for_row_for_test(&self, id: &str) -> Vec<TreeAction> {
        self.state.actions_for_row(id)
    }

    pub(crate) fn frame_actions_for_test(&self) -> Vec<TreeAction> {
        self.state.frame_actions().to_vec()
    }

    pub(crate) fn status_for_test(&self, id: &str) -> Option<(Option<String>, Option<String>)> {
        self.state
            .item(id)
            .map(|item| (item.status_text.clone(), item.badge.clone()))
    }

    pub(crate) fn loading_for_test(&self, id: &str) -> bool {
        self.state.item(id).is_some_and(|item| item.loading)
    }

    pub(crate) fn decoration_for_test(&self, id: &str, cx: &App) -> Option<ResolvedDecoration> {
        row_decoration(self.state.item(id)?, cx)
    }

    pub(crate) fn description_for_test(&self, id: &str) -> Option<String> {
        self.state
            .item(id)
            .and_then(|item| item.description.clone())
    }

    pub(crate) fn detail_for_test(&self, id: &str) -> Option<String> {
        self.state.item(id).and_then(|item| item.detail.clone())
    }
}

#[cfg(test)]
impl TreeView {
    pub(crate) fn select_item(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.state.item(id).is_none() {
            return false;
        }
        self.select(Some(id.to_owned()), cx);
        cx.notify();
        true
    }

    /// Select rows `ids`, the last one as the lead, whatever the tree's mode.
    pub(crate) fn select_items(&mut self, ids: &[&str], cx: &mut Context<Self>) {
        self.state.set_selection_mode(SelectionMode::Multiple);
        let (first, rest) = ids.split_first().expect("a row to select");
        self.select(Some((*first).to_owned()), cx);
        for id in rest {
            let effect = self.state.toggle_selected(id);
            self.apply(effect, cx);
        }
        cx.notify();
    }

    pub(crate) fn owns_provider(
        &self,
        registration: TreeProviderRegistrationId,
        owner: ExtensionKey,
    ) -> bool {
        self.state.provider().is_some_and(|provider| {
            provider.registration == registration && provider.owner == owner
        })
    }

    pub(crate) fn is_loading(&self) -> bool {
        self.state.is_loading()
    }

    pub(crate) fn lifecycle_state(&self) -> (bool, usize, bool, usize) {
        let (parents, failed) = self.state.parent_counts();
        (
            self.state.provider().is_some(),
            parents,
            self.is_loading(),
            failed,
        )
    }

    pub(crate) fn root_labels(&self) -> Vec<String> {
        self.state
            .children(&None)
            .iter()
            .map(|item| item.label.text.clone())
            .collect()
    }

    /// The rows the tree shows, before scrolling.
    pub(crate) fn row_count(&self) -> usize {
        self.state.rows().len()
    }

    /// The command row `row` is running.
    pub(crate) fn running_for_test(&self, row: &str) -> Option<String> {
        self.state.running(row).map(str::to_owned)
    }

    pub(crate) fn context_menu_open(&self) -> bool {
        self.context_menu.is_some()
    }
}
