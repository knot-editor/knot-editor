// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// Objects and arrays indent their contents; their closers end the region
// and outdent their own line, so Knot needs both indent.end and
// indent.branch where nvim-treesitter uses one.
export const json = String.raw`
[
  (object)
  (array)
] @indent.begin

; A closing bracket ends its node's indentation for the lines after it, as
; indent.end does, and outdents its own line, as indent.branch does. Knot
; needs both captures where nvim-treesitter uses one.
[
  "}"
  "]"
] @indent.end

[
  "}"
  "]"
] @indent.branch

(comment) @indent.auto
`;
