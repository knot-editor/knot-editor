//! Controls through which tests drive and observe the dispatch.

use super::*;

impl ProductCommandSource {
    pub(crate) fn new(name: &'static str) -> Self {
        Self { name: name.into() }
    }
}

impl ProductCommandDispatcher {
    pub(crate) fn last_outcome(&self) -> Option<&CommandOutcome> {
        self.last_outcome.as_ref()
    }
}

pub(crate) fn product_command_names() -> impl Iterator<Item = &'static str> {
    crate::app::commands::declarations::registry()
        .definitions()
        .map(|(name, _)| name)
}
