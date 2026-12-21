// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
// nodes captured under one name, which span from the first to the last: a
// body's contents run from its first named child to its last, and a
// parameter's outer range takes the comma before it, or after it for the
// first one.

/** `node` as an outer object, with the contents of its `list` child
 * from the first named child through the last as the inner one. */
const body = (node: string, list: string, object: string) => `
(${node}) @${object}.outer
(${node}
  (${list}
    "{" . (_) @${object}.inner (_)? @${object}.inner . "}")) @${object}.outer`;

const lists = ["function_value_parameters", "value_arguments", "type_parameters", "type_arguments"];

const parameters = lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const kotlin = String.raw`
${body("function_declaration", "function_body", "function")}
(anonymous_function) @function.outer
(lambda_literal (statements . (_) @function.inner (_)? @function.inner .)) @function.outer
(lambda_literal) @function.outer

${body("class_declaration", "class_body", "class")}
${body("class_declaration", "enum_class_body", "class")}
${body("object_declaration", "class_body", "class")}
${body("companion_object", "class_body", "class")}
${parameters}

[
  (line_comment)
  (multiline_comment)
] @comment.outer
`;
