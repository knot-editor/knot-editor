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

/** `node` as a function, with the statements of its body as the inner
 * object; the statements node runs through the final newline. */
const func = (node: string) => `
(${node}) @function.outer
(${node}
  (function_body
    (statements . (_) @function.inner (_)? @function.inner .))) @function.outer`;

const lists = ["value_arguments", "type_parameters", "type_arguments"];

const parameters = lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const swift = String.raw`
${func("function_declaration")}
${func("init_declaration")}
${func("deinit_declaration")}
(protocol_function_declaration) @function.outer
(lambda_literal (statements . (_) @function.inner (_)? @function.inner .)) @function.outer
(lambda_literal) @function.outer

${body("class_declaration", "class_body", "class")}
${body("class_declaration", "enum_class_body", "class")}
${body("protocol_declaration", "protocol_body", "class")}

; A function's parameters are direct children, with no list node.
(function_declaration "," @parameter.outer . (parameter) @parameter.inner @parameter.outer)
(function_declaration "(" . (parameter) @parameter.inner @parameter.outer . ","? @parameter.outer)
(init_declaration "," @parameter.outer . (parameter) @parameter.inner @parameter.outer)
(init_declaration "(" . (parameter) @parameter.inner @parameter.outer . ","? @parameter.outer)
${parameters}

[
  (comment)
  (multiline_comment)
] @comment.outer
`;
