// Adapted from nvim-treesitter (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. A block comment folds like nvim's other
// comment folds do.
// Nodes whose lines fold. A region ends before a closing bracket's line.
export const kotlin = String.raw`
[
  (import_list)
  (when_expression)
  (control_structure_body)
  (lambda_literal)
  (function_body)
  (primary_constructor)
  (secondary_constructor)
  (anonymous_initializer)
  (class_body)
  (enum_class_body)
  (interpolated_expression)
  (multiline_comment)
] @fold
`;
