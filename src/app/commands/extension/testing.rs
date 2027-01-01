//! Controls through which tests drive and observe the command bridge.

use super::*;

use crate::app::commands::catalog::CommandDefinition;

impl ExtensionCommandBridge {
    pub(crate) fn definitions(&self) -> impl Iterator<Item = CommandDefinition> {
        self.catalog
            .borrow()
            .definitions()
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
    }

    pub(crate) fn cancel(&mut self, invocation: CommandInvocationId) {
        self.cancel_subtree(invocation);
        if self
            .invocations
            .get(&invocation)
            .is_some_and(|node| !node.started)
        {
            self.complete(invocation, CommandOutcome::Cancelled);
        }
    }
}
