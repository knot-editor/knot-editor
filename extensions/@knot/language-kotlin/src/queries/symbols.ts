// Definitions the outline lists, in the tree-sitter tags convention. A
// function directly under the program is a function; one inside a class body
// is a method, nesting under its type.
export const kotlin = String.raw`
(package_header (identifier) @name) @definition.package
(class_declaration "class" (type_identifier) @name) @definition.class
(class_declaration "interface" (type_identifier) @name) @definition.interface
(object_declaration (type_identifier) @name) @definition.class
(companion_object (type_identifier) @name) @definition.class
(enum_entry (simple_identifier) @name) @definition.enum-member
(type_alias (type_identifier) @name) @definition.type
(secondary_constructor "constructor" @name) @definition.constructor

(source_file (function_declaration (simple_identifier) @name) @definition.function)
(function_body (statements (function_declaration (simple_identifier) @name) @definition.function))
(class_body (function_declaration (simple_identifier) @name) @definition.method)
(enum_class_body (function_declaration (simple_identifier) @name) @definition.method)

(class_body (property_declaration (variable_declaration (simple_identifier) @name)) @definition.field)
(source_file (property_declaration (variable_declaration (simple_identifier) @name)) @definition.variable)
(class_parameter (simple_identifier) @name) @definition.property
`;
