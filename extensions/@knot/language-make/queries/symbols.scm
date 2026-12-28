; Definitions the outline lists, in the tree-sitter tags convention: each
; rule target and each variable assignment or define.
(rule (targets (word) @name)) @definition.function
(variable_assignment name: (word) @name) @definition.variable
(define_directive name: (word) @name) @definition.variable
