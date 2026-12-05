// Definitions the outline lists, in the tree-sitter tags convention.
export const c = String.raw`
(function_definition
  declarator: (function_declarator
    declarator: (identifier) @name)) @definition.function

(declaration
  declarator: (function_declarator
    declarator: (identifier) @name)) @definition.function

(struct_specifier
  name: (type_identifier) @name) @definition.struct

(enum_specifier
  name: (type_identifier) @name) @definition.enum

(enumerator
  name: (identifier) @name) @definition.enum-member

(type_definition
  declarator: (type_identifier) @name) @definition.type

(field_declaration
  declarator: (field_identifier) @name) @definition.field

(preproc_function_def
  name: (identifier) @name) @definition.macro

(preproc_def
  name: (identifier) @name) @definition.macro
`;
