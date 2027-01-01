//! Shape and invariant checks of the piece tree.

use super::*;

impl Tree {
    /// Number of levels, counting the leaves.
    pub fn height(&self) -> usize {
        let mut node = &*self.root;
        let mut height = 1;
        while let Node::Internal(children) = node {
            node = &children[0].node;
            height += 1;
        }
        height
    }

    /// Assert the tree's structural invariants: uniform depth, node sizes in
    /// bounds, non-empty pieces, and summaries equal to the sum of their
    /// children.
    pub fn validate(&self) {
        fn go(node: &Node, root: bool) -> usize {
            assert!(node.entries() <= node.max_entries(), "node over capacity");
            match node {
                Node::Leaf(pieces) => {
                    assert!(root || !pieces.is_empty(), "empty leaf");
                    assert!(pieces.iter().all(|p| p.len > 0), "empty piece");
                    1
                }
                Node::Internal(children) => {
                    assert!(children.len() >= if root { 2 } else { 1 }, "thin node");
                    let depths: Vec<usize> = children
                        .iter()
                        .map(|child| {
                            assert_eq!(child.summary, child.node.summary(), "stale summary");
                            assert_eq!(child.last, child.node.last_locator(), "stale locator");
                            go(&child.node, false)
                        })
                        .collect();
                    assert!(depths.windows(2).all(|w| w[0] == w[1]), "uneven depth");
                    depths[0] + 1
                }
            }
        }
        go(&self.root, true);
        assert_eq!(self.summary, self.root.summary(), "stale tree summary");
        let pieces: Vec<Piece> = self.pieces_from(0).map(|(_, piece)| piece).collect();
        assert!(
            pieces.windows(2).all(|w| w[0].locator < w[1].locator),
            "locators out of order"
        );
    }
}
