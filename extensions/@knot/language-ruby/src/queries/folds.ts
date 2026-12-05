// Adapted from nvim-treesitter (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Loops and begin blocks fold like the
// conditionals nvim lists: each has the same multi-line `end` structure.
// Nodes whose lines fold. A region ends before a closing bracket's line.
export const ruby = String.raw`
[
  (method)
  (singleton_method)
  (class)
  (singleton_class)
  (module)
  (if)
  (unless)
  (else)
  (elsif)
  (case)
  (while)
  (until)
  (for)
  (begin)
  (block)
  (do_block)
  (lambda)
] @fold
`;
