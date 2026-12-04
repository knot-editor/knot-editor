// Definitions the outline lists, in the tree-sitter tags convention: each
// rule set, named by its selectors. At-rules with a query, such as `@media`,
// have no single node naming them, so they contribute no symbol and the rules
// they hold list at the top level.
export const css = String.raw`
(rule_set (selectors) @name) @definition.class
`;
