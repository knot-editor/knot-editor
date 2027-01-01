//! Controls through which tests drive and observe transient input.

use super::*;

impl InputView {
    /// Whether the caller watches the field and has not yet answered its
    /// current text.
    pub(crate) fn awaiting_feedback(&self, cx: &App) -> bool {
        self._changes.is_some() && self.answered.as_deref() != Some(self.text(cx).as_str())
    }
}

#[cfg(test)]
impl InputView {
    pub(crate) fn items(&self) -> &[InputCompletion] {
        &self.items
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_ref().map(SharedString::as_ref)
    }

    pub(crate) fn input(&self) -> &Entity<TextInput> {
        &self.input
    }
}

#[cfg(test)]
impl InputSpec {
    pub(crate) fn new(title: impl Into<String>, initial: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            initial: initial.into(),
            ..Self::default()
        }
    }

    pub(crate) fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    pub(crate) fn history(mut self, history: Vec<String>) -> Self {
        self.history = history;
        self
    }

    pub(crate) fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }
}
