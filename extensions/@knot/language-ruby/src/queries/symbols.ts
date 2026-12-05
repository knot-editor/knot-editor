// Definitions the outline lists, in the tree-sitter tags convention. A method
// directly under the program is a function; one inside a class or module body
// is a method, nesting under its type.
export const ruby = String.raw`
(class
  name: (constant) @name) @definition.class

(module
  name: (constant) @name) @definition.module

(program
  (method
    name: [
      (identifier) @name
      (constant) @name
    ]) @definition.function)

(body_statement
  (method
    name: [
      (identifier) @name
      (constant) @name
    ]) @definition.method)

(singleton_method
  name: [
    (identifier) @name
    (constant) @name
  ]) @definition.method
`;
