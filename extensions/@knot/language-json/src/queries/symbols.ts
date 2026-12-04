// Definitions the outline lists, in the tree-sitter tags convention: each
// object key, named by its string. The name keeps its quotes, since the
// grammar gives the key no inner content node to capture instead.
export const json = String.raw`
(pair key: (string) @name) @definition.property
`;
