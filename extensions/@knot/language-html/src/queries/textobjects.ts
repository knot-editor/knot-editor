// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Knot's own `@tag` objects: an
// element is a tag with its contents, which run from its first child to its
// last. A void or self-closing element has no contents.
export const html = String.raw`
(element) @tag.outer
(element
  (start_tag) . (_) @tag.inner (_)? @tag.inner . (end_tag)) @tag.outer

(script_element) @tag.outer
(script_element
  (start_tag) . (_) @tag.inner . (end_tag)) @tag.outer

(style_element) @tag.outer
(style_element
  (start_tag) . (_) @tag.inner . (end_tag)) @tag.outer

(comment) @comment.outer
`;
