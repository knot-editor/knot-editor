// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Nodes whose lines fold. A region ends before a closing bracket's line.
export const java = String.raw`
[
  (block)
  (class_body)
  (interface_body)
  (enum_body)
  (annotation_type_body)
  (switch_block)
  (argument_list)
  (array_initializer)
  (block_comment)
] @fold
`;
