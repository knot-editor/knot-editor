// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Elements, including script and style, fold with their end tags, and a
// multi-line comment folds like other languages' block comments.
export const html = String.raw`
[
  (element)
  (style_element)
  (script_element)
  (comment)
] @fold
`;
