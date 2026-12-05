// Definitions the outline lists, in the tree-sitter tags convention: each
// element, named by its tag.
export const xml = String.raw`
(element
  (STag (Name) @name)) @definition.class

(element
  (EmptyElemTag (Name) @name)) @definition.class
`;
