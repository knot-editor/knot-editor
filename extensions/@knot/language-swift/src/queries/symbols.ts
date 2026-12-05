// Definitions the outline lists, in the tree-sitter tags convention. An
// extension is named after its type so its methods nest under it.
export const swift = String.raw`
(class_declaration declaration_kind: "class" name: (type_identifier) @name) @definition.class
(class_declaration declaration_kind: "actor" name: (type_identifier) @name) @definition.class
(class_declaration declaration_kind: "struct" name: (type_identifier) @name) @definition.struct
(class_declaration declaration_kind: "enum" name: (type_identifier) @name) @definition.enum
(class_declaration declaration_kind: "extension" name: (user_type (type_identifier) @name)) @definition.implementation
(protocol_declaration name: (type_identifier) @name) @definition.interface
(typealias_declaration name: (type_identifier) @name) @definition.type
(associatedtype_declaration name: (type_identifier) @name) @definition.type
(enum_entry name: (simple_identifier) @name) @definition.enum-member

(source_file (function_declaration name: (simple_identifier) @name) @definition.function)
(function_body (statements (function_declaration name: (simple_identifier) @name)) @definition.function)
(class_body (function_declaration name: (simple_identifier) @name) @definition.method)
(enum_class_body (function_declaration name: (simple_identifier) @name) @definition.method)
(protocol_body (protocol_function_declaration name: (simple_identifier) @name) @definition.method)

(class_body (init_declaration "init" @name) @definition.constructor)
(enum_class_body (init_declaration "init" @name) @definition.constructor)
(protocol_body (init_declaration "init" @name) @definition.constructor)
(class_body (deinit_declaration "deinit" @name) @definition.method)
(enum_class_body (deinit_declaration "deinit" @name) @definition.method)

(class_body (subscript_declaration "subscript" @name) @definition.method)
(enum_class_body (subscript_declaration "subscript" @name) @definition.method)
(protocol_body (subscript_declaration "subscript" @name) @definition.method)

(source_file (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(enum_class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(protocol_body (protocol_property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
`;
