// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// A keyframe block list holds its keyframe blocks directly rather than in a
// block, so its opening brace lines up with the statement. It indents like a
// block, which nvim-treesitter's set leaves out.
export const css = String.raw`
[
  (block)
  (declaration)
  (keyframe_block_list)
] @indent.begin

; A closing bracket ends its node's indentation for the lines after it, as
; indent.end does, and outdents its own line, as indent.branch does. Knot
; needs both captures where nvim-treesitter uses one.
[
  "}"
  ")"
  "]"
] @indent.end

[
  "}"
  ")"
  "]"
] @indent.branch

(comment) @indent.auto
`;
