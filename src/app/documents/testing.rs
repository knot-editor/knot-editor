//! Controls through which tests drive and observe the documents.

use super::*;

impl DocumentCollection {
    /// Record the model's current revision as the document's clean
    /// baseline, as a save does, and tell recovery and observation. For a
    /// buffer reset in place in tests.
    pub(crate) fn mark_clean(&mut self, id: DocumentId, cx: &mut App) -> bool {
        let Some(document) = self.0.get(id) else {
            return false;
        };
        let revision = document.model().read(cx).revision();
        if !self.0.mark_clean(id, revision) {
            return false;
        }
        let document = self.0.get(id).expect("a re-baselined document is live");
        crate::app::recovery::publish(document, cx);
        crate::app::application_observation::changed(cx);
        true
    }
}
