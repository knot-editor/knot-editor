//! Structural selection: the syntax node to grow a selection to.

use std::ops::Range;

use super::SyntaxState;

impl SyntaxState {
    /// The smallest named node, over every layer that parses `range.start`,
    /// that holds `range` and is larger than it.
    pub fn expanded_selection(&self, range: Range<usize>) -> Option<Range<usize>> {
        self.layers_at(range.start)
            .iter()
            .filter_map(|layer| {
                let tree = layer.tree.as_ref()?;
                let mut node = tree
                    .root_node()
                    .named_descendant_for_byte_range(range.start, range.end)?;
                loop {
                    let found = node.byte_range();
                    if found.start <= range.start
                        && range.end <= found.end
                        && found.len() > range.len()
                    {
                        return Some(found);
                    }
                    node = node.parent()?;
                }
            })
            .min_by_key(|found| found.len())
    }
}
