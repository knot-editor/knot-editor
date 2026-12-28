; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_item) @function.outer
(function_item
  body: (block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(function_signature_item) @function.outer
(closure_expression body: (_) @function.inner) @function.outer


(struct_item) @class.outer
(struct_item
  body: (field_declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(union_item) @class.outer
(union_item
  body: (field_declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(enum_item) @class.outer
(enum_item
  body: (enum_variant_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(trait_item) @class.outer
(trait_item
  body: (declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(impl_item) @class.outer
(impl_item
  body: (declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(mod_item) @class.outer
(mod_item
  body: (declaration_list
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(closure_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(closure_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(type_arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(type_arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(tuple_pattern "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(tuple_pattern . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(tuple_struct_pattern "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(tuple_struct_pattern . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(tuple_expression "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(tuple_expression . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(tuple_type "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(tuple_type . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

[
  (line_comment)
  (block_comment)
] @comment.outer
