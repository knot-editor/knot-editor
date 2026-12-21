// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
// nodes captured under one name, which span from the first to the last: a
// body's contents run from its first named child to its last, and a
// parameter's outer range takes the comma before it, or after it for the
// first one.

export const bash = String.raw`
(function_definition) @function.outer
(function_definition
  body: (compound_statement "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer

(comment) @comment.outer
`;
