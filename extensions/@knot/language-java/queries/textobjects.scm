; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(method_declaration) @function.outer
(method_declaration
  body: (block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(constructor_declaration) @function.outer
(constructor_declaration
  body: (constructor_body
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(lambda_expression body: (_) @function.inner) @function.outer


(class_declaration) @class.outer
(class_declaration
  body: (class_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(record_declaration) @class.outer
(record_declaration
  body: (class_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(interface_declaration) @class.outer
(interface_declaration
  body: (interface_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(enum_declaration) @class.outer
(enum_declaration
  body: (enum_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(annotation_type_declaration) @class.outer
(annotation_type_declaration
  body: (annotation_type_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(formal_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(formal_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(argument_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(argument_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

[
  (line_comment)
  (block_comment)
] @comment.outer
