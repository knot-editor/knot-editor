// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
// nodes captured under one name, which span from the first to the last: a
// body's contents run from its first named child to its last, and a
// parameter's outer range takes the comma before it, or after it for the
// first one.

/** `node` as an outer object, with the contents of its body in `field`
 * from the first named child through the last as the inner one. */
const body = (node: string, field: string, list: string, object: string) => `
(${node}) @${object}.outer
(${node}
  ${field}: (${list}
    "{" . (_) @${object}.inner (_)? @${object}.inner . "}")) @${object}.outer`;

const lists = [
  "parameter_list",
  "argument_list",
  "template_parameter_list",
  "template_argument_list",
  "initializer_list",
];

const parameters = lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const cpp = String.raw`
${body("function_definition", "body", "compound_statement", "function")}
(lambda_expression body: (compound_statement "{" . (_) @function.inner (_)? @function.inner . "}")) @function.outer
(lambda_expression) @function.outer

${body("class_specifier", "body", "field_declaration_list", "class")}
${body("struct_specifier", "body", "field_declaration_list", "class")}
${body("union_specifier", "body", "field_declaration_list", "class")}
${body("enum_specifier", "body", "enumerator_list", "class")}
${body("namespace_definition", "body", "declaration_list", "class")}
${parameters}

(comment) @comment.outer
`;
