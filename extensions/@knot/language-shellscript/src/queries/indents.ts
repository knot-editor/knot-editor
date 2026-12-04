// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// A block keyword on its own line (`then`, `do`, `else`) outdents to its
// opener, while the lines a compound node spans indent one level.
export const bash = String.raw`
[
  (if_statement)
  (for_statement)
  (while_statement)
  (c_style_for_statement)
  (case_statement)
  (function_definition)
  (compound_statement)
  (subshell)
  (command_substitution)
  (case_item)
] @indent.begin

; A loop body indents once for its statement: do_group is not a begin
; because it starts on a different row than its statement when "do" sits on
; its own line, and counting both would indent the body twice.
; An unclosed "case" header parses as an ERROR holding the header's words,
; since the grammar only builds a case_statement once the body closes. It
; indents like one, so patterns and bodies keep their levels while the
; header is still open.
(
  (ERROR
    "case" . _) @indent.begin
)

[
  "fi"
  "done"
  "esac"
  "}"
  ")"
  "then"
  "do"
  (elif_clause)
  (else_clause)
] @indent.branch

; A closing keyword ends its node's indentation for the lines after it, as
; indent.end does, and outdents its own line, as indent.branch does. Knot
; needs both captures where nvim-treesitter uses one. A pattern's ")" is
; only a branch: it closes no construct, so the line after a pattern still
; indents for its body.
[
  "fi"
  "done"
  "esac"
  "}"
] @indent.end

; A case terminator closes its item: the next pattern lines up with the
; last one instead of indenting under the body.
[
  ";;"
  ";&"
  ";;&"
] @indent.dedent

; Literal content keeps its indentation: indenting a heredoc or a continued
; string would change the value.
[
  (string)
  (raw_string)
  (ansi_c_string)
  (heredoc_body)
] @indent.ignore
`;
