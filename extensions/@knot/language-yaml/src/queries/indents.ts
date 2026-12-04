// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// A mapping pair with a nested block and each sequence item indent their
// contents.
export const yaml = String.raw`
[
  (block_mapping_pair
    value: (block_node))
  (block_sequence_item)
] @indent.begin

; A key with no value yet opens a block, so Enter after "key:" indents.
(
  (block_mapping_pair
    key: (_)
    !value) @indent.begin
  (#set! indent.immediate)
)

(ERROR) @indent.auto
`;
