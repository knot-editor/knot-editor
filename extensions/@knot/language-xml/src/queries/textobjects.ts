// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Knot's own `@tag` objects: an
// element is a tag with its contents, an empty-element tag has none.
export const xml = String.raw`
(element) @tag.outer
(element
  (STag) . (content) @tag.inner . (ETag)) @tag.outer

(Comment) @comment.outer
`;
