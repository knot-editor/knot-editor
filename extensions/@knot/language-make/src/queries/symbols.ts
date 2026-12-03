// Definitions the outline lists, in the tree-sitter tags convention: each
// rule target and each variable assignment or define.
export const make = String.raw`
(rule (targets (word) @name)) @definition.function
(variable_assignment name: (word) @name) @definition.variable
(define_directive name: (word) @name) @definition.variable
`;
