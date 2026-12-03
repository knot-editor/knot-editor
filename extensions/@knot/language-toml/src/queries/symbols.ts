// Definitions the outline lists, in the tree-sitter tags convention: each
// table and array-of-tables entry, named by its key.
export const toml = String.raw`
(table . [(bare_key) (dotted_key) (quoted_key)] @name) @definition.table
(table_array_element . [(bare_key) (dotted_key) (quoted_key)] @name) @definition.table
`;
