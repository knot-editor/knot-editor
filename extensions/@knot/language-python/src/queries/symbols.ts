// Definitions the outline lists, in the tree-sitter tags convention. A
// function directly in a class body is a method.
export const python = String.raw`
(class_definition name: (identifier) @name) @definition.class

(module [
  (function_definition name: (identifier) @name) @definition.function
  (decorated_definition (function_definition name: (identifier) @name) @definition.function)
])
(function_definition body: (block [
  (function_definition name: (identifier) @name) @definition.function
  (decorated_definition (function_definition name: (identifier) @name) @definition.function)
]))
(class_definition body: (block [
  (function_definition name: (identifier) @name) @definition.method
  (decorated_definition (function_definition name: (identifier) @name) @definition.method)
]))
`;
