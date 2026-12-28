; Definitions the outline lists: what each CREATE statement creates, named by
; its object reference, so a qualified name reads whole. The name follows the
; statement's keyword, or the `IF NOT EXISTS` after it where the grammar has one.
(create_table (keyword_table) . (object_reference) @name) @definition.table
(create_table (keyword_exists) . (object_reference) @name) @definition.table
(create_view (keyword_view) . (object_reference) @name) @definition.table
(create_view (keyword_exists) . (object_reference) @name) @definition.table
(create_materialized_view (keyword_view) . (object_reference) @name) @definition.table
(create_materialized_view (keyword_exists) . (object_reference) @name) @definition.table
(create_sequence (keyword_sequence) . (object_reference) @name) @definition.variable
(create_sequence (keyword_exists) . (object_reference) @name) @definition.variable
(create_type (keyword_type) . (object_reference) @name) @definition.type
(create_function (keyword_function) . (object_reference) @name) @definition.function
(create_procedure (keyword_procedure) . (object_reference) @name) @definition.function
(create_procedure (keyword_exists) . (object_reference) @name) @definition.function
(create_trigger (keyword_trigger) . (object_reference) @name) @definition.event
(create_trigger (keyword_exists) . (object_reference) @name) @definition.event
(create_index column: (identifier) @name) @definition.key
(create_schema (identifier) @name) @definition.namespace
(create_database (identifier) @name) @definition.module
(create_role (identifier) @name) @definition.object
(create_extension (identifier) @name) @definition.package
