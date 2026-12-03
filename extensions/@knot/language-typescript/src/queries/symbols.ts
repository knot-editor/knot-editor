// Definitions the outline lists, in the tree-sitter tags convention. Classes
// and functions nest by containment; a variable is listed only when it holds
// a function.
export const ecma = String.raw`
(class_declaration name: (_) @name) @definition.class
(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(method_definition name: (_) @name) @definition.method
(variable_declarator
  name: (identifier) @name
  value: [(arrow_function) (function_expression)]) @definition.function
`;

export const javascript = String.raw`
(field_definition property: (_) @name) @definition.field
`;

export const typescript = String.raw`
(abstract_class_declaration name: (_) @name) @definition.class
(interface_declaration name: (type_identifier) @name) @definition.interface
(enum_declaration name: (identifier) @name) @definition.enum
(enum_body [
  (property_identifier) @name @definition.enum-member
  (enum_assignment name: (property_identifier) @name) @definition.enum-member
])
(type_alias_declaration name: (type_identifier) @name) @definition.type
(internal_module name: (_) @name) @definition.namespace
(method_signature name: (_) @name) @definition.method
(abstract_method_signature name: (_) @name) @definition.method
(public_field_definition name: (_) @name) @definition.field
(property_signature name: (_) @name) @definition.property
`;
