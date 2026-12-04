// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Nodes whose lines fold. A quantified import folds each statement on its
// own, so the plus is dropped. A keyframes statement folds as a whole, and a
// multi-line comment folds like other languages' block comments. A rule's
// closing brace belongs to its inner block, so a folded rule hides it.
export const css = String.raw`
[
  (rule_set)
  (at_rule)
  (supports_statement)
  (media_statement)
  (keyframes_statement)
  (keyframe_block)
  (import_statement)
  (comment)
] @fold
`;
