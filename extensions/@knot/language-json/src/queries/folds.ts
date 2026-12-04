// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Nodes whose lines fold. Single-line literals never form a region, and a
// region ends before its closing bracket's line, so the closer stays visible.
export const json = String.raw`
[
  (object)
  (array)
  (comment)
] @fold
`;
