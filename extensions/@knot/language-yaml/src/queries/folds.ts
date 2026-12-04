// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Mapping pairs and sequence items fold; a single-line one never forms a
// region.
export const yaml = String.raw`
[
  (block_mapping_pair)
  (block_sequence_item)
] @fold
`;
