//! What tests observe of the workspace.

use super::*;

impl WorkspaceSnapshot {
    pub fn first_root(&self) -> Option<&ResourceUri> {
        self.roots().first().map(|root| &root.uri)
    }
}
