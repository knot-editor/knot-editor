; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. A parameter's outer range
; takes the comma before it, or after it for the first one.
(table (pair) @parameter.inner @parameter.outer)


(inline_table "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(inline_table . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(array "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(array . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)

(comment) @comment.outer
