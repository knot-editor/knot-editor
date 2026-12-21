// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. A parameter's outer range
// takes the comma before it, or after it for the first one.
export const toml = String.raw`
(table (pair) @parameter.inner @parameter.outer)

${["inline_table", "array"].map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("")}

(comment) @comment.outer
`;
