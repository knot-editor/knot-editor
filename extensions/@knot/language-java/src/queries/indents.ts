// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
export const java = String.raw`
[
  (class_body)
  (enum_body)
  (interface_body)
  (constructor_body)
  (annotation_type_body)
  (block)
  (switch_block)
  (array_initializer)
  (argument_list)
  (formal_parameters)
  (annotation_argument_list)
  (element_value_array_initializer)
  (switch_rule)
] @indent.begin

; A case group indents the line after its label even before it holds a
; statement, so Enter after a case label holds the body. The colon ending
; the label sits directly in the group, which may still be a single line.
(
  (switch_block_statement_group) @indent.begin
  (#set! indent.immediate)
)

(expression_statement
  (method_invocation) @indent.begin)

; A closing bracket ends its node's indentation for the lines after it, as
; indent.end does, and outdents its own line, as indent.branch does. Knot
; needs both captures where nvim-treesitter uses one.
[
  "}"
  ")"
  "]"
] @indent.end

[
  "}"
  ")"
  "]"
] @indent.branch

(line_comment) @indent.ignore

(block_comment) @indent.auto
`;
