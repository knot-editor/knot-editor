; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_declaration) @function.outer
(function_declaration
  (function_body
    (statements . (_) @function.inner (_)? @function.inner .))) @function.outer

(init_declaration) @function.outer
(init_declaration
  (function_body
    (statements . (_) @function.inner (_)? @function.inner .))) @function.outer

(deinit_declaration) @function.outer
(deinit_declaration
  (function_body
    (statements . (_) @function.inner (_)? @function.inner .))) @function.outer
(protocol_function_declaration) @function.outer
(lambda_literal (statements . (_) @function.inner (_)? @function.inner .)) @function.outer
(lambda_literal) @function.outer


(class_declaration) @class.outer
(class_declaration
  (class_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(class_declaration) @class.outer
(class_declaration
  (enum_class_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(protocol_declaration) @class.outer
(protocol_declaration
  (protocol_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

; A function's parameters are direct children, with no list node.
(function_declaration "," @parameter.outer . (parameter) @parameter.inner @parameter.outer)
(function_declaration "(" . (parameter) @parameter.inner @parameter.outer . ","? @parameter.outer)
(init_declaration "," @parameter.outer . (parameter) @parameter.inner @parameter.outer)
(init_declaration "(" . (parameter) @parameter.inner @parameter.outer . ","? @parameter.outer)

(value_arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(value_arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

[
  (comment)
  (multiline_comment)
] @comment.outer
