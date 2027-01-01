//! Controls through which tests set up and observe a buffer.

use super::*;

/// An extension to own contributions in tests.
pub fn fixture_owner() -> ExtensionKey {
    ExtensionKey::new(
        knot_protocol::ExtensionId::new(1),
        knot_protocol::ExtensionLifecycleId::new(1),
    )
}

impl BufferModel {
    /// The syntax state, for a test.
    pub fn syntax_for_test(&self) -> Option<&SyntaxState> {
        self.syntax.as_ref()
    }

    pub fn set_syntax_budget(&mut self, budget: Duration) {
        self.syntax_budget = budget;
    }

    /// How many anchored ranges the buffer tracks, for a test.
    pub fn anchored_range_count(&self) -> usize {
        self.anchored_ranges.len()
    }

    /// Replace the complete text as a fresh buffer would hold it: no undo
    /// history, anchored ranges, contributions, marks, or pending changes
    /// survive. Language, document identity, and access policy are kept; the
    /// syntax tree is rebuilt from scratch. The revision advances, so the
    /// caller re-baselines any clean state recorded against the old one. For
    /// reusing a buffer in tests; production loads build a new model.
    pub fn reset_to_text(&mut self, text: &str) {
        assert!(self.open, "cannot reset a closed buffer");
        self.anchored_ranges.clear();
        self.contributions = ContributionRegistry::new();
        self.marks.clear();
        let syntax = self.syntax.take();
        let seq = self.buffer.edit_seq();
        self.buffer.replace(0..self.buffer.len(), text);
        self.observe_committed_edits(seq);
        self.set_syntax(syntax.as_ref().map(SyntaxState::restarted));
        self.history = EditHistory::default();
        self.history_view_restore = None;
        self.pending_changes.clear();
        self.line_changes.clear();
        self.committing_lines = None;
        self.snapshot_cache.get_mut().take();
        self.content_state = self.allocate_content_state();
        self.advance_revision();
    }

    pub fn replace_grouped(
        &mut self,
        range: Range<usize>,
        text: &str,
        grouping: EditGrouping,
    ) -> Result<bool, BufferAccessError> {
        self.replace_recorded(range, text, Some(grouping), None)
    }
}
