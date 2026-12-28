; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(method) @function.outer
(method body: (_) @function.inner) @function.outer
(singleton_method) @function.outer
(singleton_method body: (_) @function.inner) @function.outer
(do_block) @function.outer
(do_block body: (_) @function.inner) @function.outer
(block) @function.outer
(block body: (_) @function.inner) @function.outer

(class) @class.outer
(class body: (_) @class.inner) @class.outer
(module) @class.outer
(module body: (_) @class.inner) @class.outer
(singleton_class) @class.outer
(singleton_class (_) @class.inner .) @class.outer

(method_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(method_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(block_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(block_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(lambda_parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(lambda_parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(argument_list "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(argument_list . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
