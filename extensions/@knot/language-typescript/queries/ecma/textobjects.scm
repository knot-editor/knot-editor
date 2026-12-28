; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_declaration) @function.outer
(function_declaration
  body: (statement_block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(generator_function_declaration) @function.outer
(generator_function_declaration
  body: (statement_block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(function_expression) @function.outer
(function_expression
  body: (statement_block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(generator_function) @function.outer
(generator_function
  body: (statement_block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(method_definition) @function.outer
(method_definition
  body: (statement_block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(arrow_function) @function.outer
(arrow_function
  body: (statement_block
    "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(arrow_function body: (expression) @function.inner) @function.outer


(class_declaration) @class.outer
(class_declaration
  body: (class_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(class) @class.outer
(class
  body: (class_body
    "{" . (_) @class.inner (_)? @class.inner . "}")) @class.outer

(formal_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(formal_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
