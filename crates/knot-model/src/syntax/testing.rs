//! What tests observe of the syntax state.

use super::*;

impl SyntaxState {
    /// How many nodes the root layer's tree holds, for a test of its memory.
    pub fn root_tree_nodes(&self) -> usize {
        self.root
            .tree
            .as_ref()
            .map_or(0, |tree| tree.root_node().descendant_count())
    }
}
