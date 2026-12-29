//! The inline edit of a row's label or of a new row. The view owns the text
//! field; the state decides when the typed text is accepted or dismissed.
//!
//! When the caller validates, a commit waits for its answer about the current
//! text and is blocked by a message.

use knot_protocol::IconRef;

use super::{TreeEffect, TreeState};

/// What an inline edit changes.
#[derive(Clone, Debug, PartialEq)]
pub enum EditTarget {
    /// The label of the row with this ID.
    Label(String),
    /// A new row, shown first among the children of `parent`.
    New {
        parent: String,
        icon: Option<IconRef>,
    },
}

impl EditTarget {
    /// The row the edit needs: the renamed one, or the new row's parent.
    pub fn row(&self) -> &str {
        match self {
            Self::Label(id) => id,
            Self::New { parent, .. } => parent,
        }
    }
}

/// How an inline edit ends.
#[derive(Clone, Debug, PartialEq)]
pub enum EditDecision {
    Accept(String),
    Dismiss,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowEdit {
    pub(super) target: EditTarget,
    /// What is wrong with the answered text, shown under the field.
    pub(super) message: Option<String>,
    /// Whether the caller validates the typed text.
    watched: bool,
    /// The text the caller last answered.
    answered: Option<String>,
    /// A commit waiting for the answer to the current text.
    commit_when_clean: bool,
}

impl TreeState {
    /// Show an inline edit of `target` among the rows, replacing any other,
    /// and expand the parent of a new row. `watched` says that the caller
    /// validates the typed text.
    pub fn begin_edit(&mut self, target: EditTarget, watched: bool) -> Option<TreeEffect> {
        let effect = match &target {
            EditTarget::New { parent, .. } => self.expand(parent),
            EditTarget::Label(_) => None,
        };
        self.edit = Some(RowEdit {
            target,
            message: None,
            watched,
            answered: None,
            commit_when_clean: false,
        });
        self.rows_changed();
        effect
    }

    pub fn end_edit(&mut self) {
        self.edit = None;
        self.rows_changed();
    }

    pub fn edit_target(&self) -> Option<&EditTarget> {
        self.edit.as_ref().map(|edit| &edit.target)
    }

    pub fn edit_message(&self) -> Option<&str> {
        self.edit.as_ref()?.message.as_deref()
    }

    pub fn edit_watched(&self) -> bool {
        self.edit.as_ref().is_some_and(|edit| edit.watched)
    }

    /// Whether the row the edit needs left the tree.
    pub fn edit_orphaned(&self) -> bool {
        self.edit_target()
            .is_some_and(|target| self.item(target.row()).is_none())
    }

    /// Commit `text`, the field's current value; none keeps the edit open.
    /// `lost_focus` is a commit the field did not ask for: a rejected value
    /// then dismisses. So does an empty new row.
    pub fn commit_edit(&mut self, text: &str, lost_focus: bool) -> Option<EditDecision> {
        let edit = self.edit.as_mut()?;
        if matches!(edit.target, EditTarget::New { .. }) && text.is_empty() {
            return Some(EditDecision::Dismiss);
        }
        if edit.watched {
            if edit.answered.as_deref() != Some(text) {
                edit.commit_when_clean = true;
                return None;
            }
            if edit.message.is_some() {
                return lost_focus.then_some(EditDecision::Dismiss);
            }
        }
        Some(EditDecision::Accept(text.to_owned()))
    }

    /// Take the caller's message about `delivered`, unless the field, now
    /// holding `text`, has changed since. Accepts a waiting commit that the
    /// message does not block.
    pub fn answer_edit(
        &mut self,
        text: &str,
        delivered: Option<&str>,
        message: Option<String>,
    ) -> Option<EditDecision> {
        let edit = self.edit.as_mut()?;
        if delivered != Some(text) {
            return None;
        }
        edit.message = message.filter(|message| !message.is_empty());
        edit.answered = Some(text.to_owned());
        let commit = std::mem::take(&mut edit.commit_when_clean) && edit.message.is_none();
        self.rows_changed();
        commit.then(|| EditDecision::Accept(text.to_owned()))
    }
}
