// Definitions the outline lists, in the tree-sitter tags convention. A
// function directly under the translation unit, a namespace or linkage body,
// or a template header is a function; one inside a class body is a method.
export const cpp = String.raw`
(translation_unit
  [(function_definition
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function
   (declaration
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function])

(declaration_list
  [(function_definition
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function
   (declaration
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function])

(template_declaration
  [(function_definition
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function
   (declaration
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function])

(linkage_specification
  [(function_definition
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function
   (declaration
     declarator: (function_declarator
       declarator: (identifier) @name)) @definition.function])

; An out-of-class definition or prototype names its member.
[(function_definition
   declarator: (function_declarator
     declarator: (qualified_identifier
       name: [(identifier) (field_identifier)] @name))) @definition.function
 (declaration
   declarator: (function_declarator
     declarator: (qualified_identifier
       name: [(identifier) (field_identifier)] @name))) @definition.function]

[(function_definition
   declarator: (function_declarator
     declarator: (qualified_identifier
       name: (template_function
         (identifier) @name)))) @definition.function
 (declaration
   declarator: (function_declarator
     declarator: (qualified_identifier
       name: (template_function
         (identifier) @name)))) @definition.function]

(field_declaration_list
  [(function_definition
     declarator: (function_declarator
       declarator: [(identifier) (field_identifier) (operator_name)] @name)) @definition.method
   (field_declaration
     declarator: (function_declarator
       declarator: [(identifier) (field_identifier) (operator_name)] @name)) @definition.method
   (declaration
     declarator: (function_declarator
       declarator: [(identifier) (field_identifier) (operator_name)] @name)) @definition.method])

(field_declaration_list
  [(function_definition
     declarator: (function_declarator
       declarator: (destructor_name
         (identifier) @name))) @definition.method
   (declaration
     declarator: (function_declarator
       declarator: (destructor_name
         (identifier) @name))) @definition.method])

(struct_specifier
  name: (type_identifier) @name) @definition.struct

(class_specifier
  name: (type_identifier) @name) @definition.class

(enum_specifier
  name: (type_identifier) @name) @definition.enum

(enumerator
  name: (identifier) @name) @definition.enum-member

(type_definition
  declarator: (type_identifier) @name) @definition.type

(alias_declaration
  name: (type_identifier) @name) @definition.type

(concept_definition
  name: (identifier) @name) @definition.interface

(namespace_definition
  name: (namespace_identifier) @name) @definition.namespace

(namespace_definition
  name: (nested_namespace_specifier) @name) @definition.namespace

(namespace_alias_definition
  name: (namespace_identifier) @name) @definition.namespace

(field_declaration
  declarator: (field_identifier) @name) @definition.field

[(function_definition
   declarator: (function_declarator
     declarator: (operator_name) @name)) @definition.function
 (declaration
   declarator: (function_declarator
     declarator: (operator_name) @name)) @definition.function]

(preproc_function_def
  name: (identifier) @name) @definition.macro

(preproc_def
  name: (identifier) @name) @definition.macro
`;
