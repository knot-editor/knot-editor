// Nodes whose lines fold: each rule with its recipe, conditionals, and
// multi-line variable definitions.
export const make = String.raw`
[
  (rule)
  (conditional)
  (define_directive)
] @fold
`;
