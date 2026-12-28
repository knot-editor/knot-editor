; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_definition) @function.outer
(function_definition body: (block) @function.inner) @function.outer
(lambda body: (_) @function.inner) @function.outer

(class_definition) @class.outer
(class_definition body: (block) @class.inner) @class.outer

(parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(lambda_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(lambda_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(argument_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(argument_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
