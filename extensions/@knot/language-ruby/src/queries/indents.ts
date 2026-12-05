// Adapted from nvim-treesitter (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE.
export const ruby = String.raw`
[
  (class)
  (singleton_class)
  (method)
  (singleton_method)
  (module)
  (call)
  (if)
  (block)
  (do_block)
  (hash)
  (array)
  (argument_list)
  (case)
  (while)
  (until)
  (for)
  (begin)
  (unless)
  (assignment)
  (parenthesized_statements)
] @indent.begin

[
  "end"
  ")"
  "}"
  "]"
] @indent.end

[
  "end"
  ")"
  "}"
  "]"
  (when)
  (elsif)
  (else)
  (rescue)
  (ensure)
] @indent.branch

(comment) @indent.ignore

(string) @indent.auto

; Typing a method body before its end is a parse error, so the method
; node the rule above needs does not exist yet.
(ERROR
  "def") @indent.begin
`;
