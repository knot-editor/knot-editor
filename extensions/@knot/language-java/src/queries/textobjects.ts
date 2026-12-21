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

const lists = ["formal_parameters", "argument_list", "type_arguments", "type_parameters"];

const parameters = lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const java = String.raw`
${body("method_declaration", "body", "block", "function")}
${body("constructor_declaration", "body", "constructor_body", "function")}
(lambda_expression body: (_) @function.inner) @function.outer

${body("class_declaration", "body", "class_body", "class")}
${body("record_declaration", "body", "class_body", "class")}
${body("interface_declaration", "body", "interface_body", "class")}
${body("enum_declaration", "body", "enum_body", "class")}
${body("annotation_type_declaration", "body", "annotation_type_body", "class")}
${parameters}

[
  (line_comment)
  (block_comment)
] @comment.outer
`;
