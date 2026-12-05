// Adapted from nvim-treesitter (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE.
// Nodes whose lines fold. A region ends before a closing bracket's line.
export const lua = String.raw`
[
  (do_statement)
  (while_statement)
  (repeat_statement)
  (if_statement)
  (for_statement)
  (function_declaration)
  (function_definition)
  (parameters)
  (arguments)
  (table_constructor)
  ; Long comments and strings span lines; short ones span one line, so only
  ; the multi-line regions fold.
  (comment)
  (string)
] @fold
`;
