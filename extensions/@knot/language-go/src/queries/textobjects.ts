// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
// nodes captured under one name, which span from the first to the last: a
// body's contents run from its first named child to its last, and a
// parameter's outer range takes the comma before it, or after it for the
// first one.

/** `node` as a function, with the statements of its block as the inner
 * object; the statement list itself runs through the final newline. */
const func = (node: string) => `
(${node}) @function.outer
(${node}
  body: (block
    (statement_list . (_) @function.inner (_)? @function.inner .))) @function.outer`;

const lists = ["parameter_list", "argument_list", "type_parameter_list", "type_arguments"];

const parameters = lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const go = String.raw`
${func("function_declaration")}
${func("method_declaration")}
${func("func_literal")}

(type_declaration (type_spec type: (struct_type))) @class.outer
(type_declaration
  (type_spec type: (struct_type (field_declaration_list "{" . (_) @class.inner (_)? @class.inner . "}")))) @class.outer
(type_declaration (type_spec type: (interface_type))) @class.outer
(type_declaration
  (type_spec type: (interface_type "{" . (_) @class.inner (_)? @class.inner . "}"))) @class.outer
${parameters}

(comment) @comment.outer
`;
