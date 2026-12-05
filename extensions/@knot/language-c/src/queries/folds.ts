// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Nodes whose lines fold. A region ends before a closing bracket's line.
export const c = String.raw`
[
  (for_statement)
  (if_statement)
  (while_statement)
  (do_statement)
  (switch_statement)
  (case_statement)
  (function_definition)
  (struct_specifier)
  (enum_specifier)
  (compound_statement)
  (preproc_if)
  (preproc_elif)
  (preproc_else)
  (preproc_ifdef)
  (preproc_function_def)
  (initializer_list)
  (gnu_asm_expression)
  (preproc_include)+
  ; The grammar has one comment node for both line and block comments;
  ; single-line comments span one line, so only block comments fold.
  (comment)
] @fold
`;
