// The 0.3.8 grammar ships no indents query, so this follows its structure:
// a statement-level node indents its body, never the body itself, so a body
// on the next line indents once. A bare `->` is a parse error until its body
// lands, and the error recovery indents it like an unclosed delimiter.
export const kotlin = String.raw`
[
  (function_body)
  (class_body)
  (enum_class_body)
  (lambda_literal)
  (when_expression)
  (when_entry)
  (if_expression)
  (for_statement)
  (while_statement)
  (do_while_statement)
  (try_expression)
  (primary_constructor)
  (function_value_parameters)
  (value_arguments)
] @indent.begin

(if_expression
  "else" @indent.branch)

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

(multiline_comment) @indent.auto

; A multiline string is content: reindenting it would change the value.
(string_literal) @indent.ignore
`;
