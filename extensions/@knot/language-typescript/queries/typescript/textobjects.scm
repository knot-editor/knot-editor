; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_signature) @function.outer
(method_signature) @function.outer
(abstract_method_signature) @function.outer


(abstract_class_declaration) @class.outer
(abstract_class_declaration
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

(type_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
