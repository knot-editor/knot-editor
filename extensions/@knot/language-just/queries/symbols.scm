; Definitions the outline lists, in the tree-sitter tags convention: each
; recipe, variable assignment, alias, and module.
(recipe_header name: (identifier) @name) @definition.function
(assignment left: (identifier) @name) @definition.variable
(alias left: (identifier) @name) @definition.variable
(module name: (identifier) @name) @definition.module
