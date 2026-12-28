; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_definition) @function.outer
(function_definition
  body: (compound_statement
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(lambda_expression body: (compound_statement "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(lambda_expression) @function.outer


(class_specifier) @class.outer
(class_specifier
  body: (field_declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(struct_specifier) @class.outer
(struct_specifier
  body: (field_declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(union_specifier) @class.outer
(union_specifier
  body: (field_declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(enum_specifier) @class.outer
(enum_specifier
  body: (enumerator_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(namespace_definition) @class.outer
(namespace_definition
  body: (declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(parameter_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameter_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(argument_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(argument_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(template_parameter_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(template_parameter_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(template_argument_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(template_argument_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(initializer_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(initializer_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
