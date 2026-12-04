// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// A switch or select body holds its cases directly rather than in a block, so
// its closing brace lines up with the statement. The brace patterns below
// capture it as indent.begin with indent.immediate and indent.start_at_same_line,
// so it indents its own line, cancelling the outdent the plain indent.branch
// below applies to every closing bracket; the line keeps its level. Knot
// applies both captures to the same brace. Typing the brace still outdents
// the line through indent.branch reaching the caret.
// Raw strings are ignored rather than auto-indented, since their lines'
// indentation is content, and block comments move with their first line.
export const go = String.raw`
[
  (import_declaration)
  (const_declaration)
  (var_declaration)
  (type_declaration)
  (func_literal)
  (literal_value)
  (expression_case)
  (communication_case)
  (type_case)
  (default_case)
  (block)
  (call_expression)
  (parameter_list)
  (field_declaration_list)
  (interface_type)
] @indent.begin

(
  (expression_switch_statement "}" @indent.begin)
  (#set! indent.immediate)
  (#set! indent.start_at_same_line)
)

(
  (type_switch_statement "}" @indent.begin)
  (#set! indent.immediate)
  (#set! indent.start_at_same_line)
)

(
  (select_statement "}" @indent.begin)
  (#set! indent.immediate)
  (#set! indent.start_at_same_line)
)

; A closing bracket ends its node's indentation for the lines after it, as
; indent.end does, and outdents its own line, as indent.branch does. Knot
; needs both captures where nvim-treesitter uses one.
[
  "}"
  ")"
] @indent.end

[
  "}"
  ")"
] @indent.branch

(raw_string_literal) @indent.ignore

(comment) @indent.auto
`;
