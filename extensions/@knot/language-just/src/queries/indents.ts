// Adapted from tree-sitter-just (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// A recipe indents its body, and the lines of a multi-line string are content.
export const just = String.raw`
[
  (recipe)
  (string)
  (external_command)
] @indent.begin

(comment) @indent.auto
`;
