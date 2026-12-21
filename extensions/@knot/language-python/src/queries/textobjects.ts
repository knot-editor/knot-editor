// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
// nodes captured under one name, which span from the first to the last: a
// body's contents run from its first named child to its last, and a
// parameter's outer range takes the comma before it, or after it for the
// first one.


const parameters = (lists: string[]) => lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const python = String.raw`
(function_definition) @function.outer
(function_definition body: (block) @function.inner) @function.outer
(lambda body: (_) @function.inner) @function.outer

(class_definition) @class.outer
(class_definition body: (block) @class.inner) @class.outer
${parameters(["parameters", "lambda_parameters", "argument_list"])}

(comment) @comment.outer
`;
