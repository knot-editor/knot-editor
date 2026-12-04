// Definitions the outline lists, in the tree-sitter tags convention: each
// block mapping key, named by its text.
export const yaml = String.raw`
(block_mapping_pair key: (_) @name) @definition.property
`;
