; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_declaration) @function.outer
(function_declaration
  body: (block
    (statement_list . (_) @function.inner (_)? @function.inner .))) @function.outer

(method_declaration) @function.outer
(method_declaration
  body: (block
    (statement_list . (_) @function.inner (_)? @function.inner .))) @function.outer

(func_literal) @function.outer
(func_literal
  body: (block
    (statement_list . (_) @function.inner (_)? @function.inner .))) @function.outer

(type_declaration (type_spec type: (struct_type))) @class.outer
(type_declaration
  (type_spec type: (struct_type (field_declaration_list "{" . (_) @class.inner (_)? @class.inner . "}")))) @class.outer
(type_declaration (type_spec type: (interface_type))) @class.outer
(type_declaration
  (type_spec type: (interface_type "{" . (_) @class.inner (_)? @class.inner . "}"))) @class.outer

(parameter_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameter_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(argument_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(argument_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_parameter_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_parameter_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
