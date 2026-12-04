// Definitions the outline lists, in the tree-sitter tags convention: each
// named build stage.
export const dockerfile = String.raw`
(from_instruction as: (image_alias) @name) @definition.module
`;
