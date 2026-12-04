// Definitions the outline lists, in the tree-sitter tags convention: each
// element carrying an `id` attribute, named by that id.
export const html = String.raw`
((element
  (start_tag
    (attribute
      (attribute_name) @_attr
      (quoted_attribute_value
        (attribute_value) @name)))) @definition.class
  (#eq? @_attr "id"))
`;
