; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
(function_declaration) @function.outer
(function_declaration body: (block) @function.inner) @function.outer
(function_definition) @function.outer
(function_definition body: (block) @function.inner) @function.outer

(parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(arguments "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(arguments . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
