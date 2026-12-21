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
  "parameters",
  "closure_parameters",
  "type_parameters",
  "arguments",
  "type_arguments",
  "tuple_pattern",
  "tuple_struct_pattern",
  "tuple_expression",
  "tuple_type",
];

const parameters = lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const rust = String.raw`
${body("function_item", "body", "block", "function")}
(function_signature_item) @function.outer
(closure_expression body: (_) @function.inner) @function.outer

${body("struct_item", "body", "field_declaration_list", "class")}
${body("union_item", "body", "field_declaration_list", "class")}
${body("enum_item", "body", "enum_variant_list", "class")}
${body("trait_item", "body", "declaration_list", "class")}
${body("impl_item", "body", "declaration_list", "class")}
${body("mod_item", "body", "declaration_list", "class")}
${parameters}

[
  (line_comment)
  (block_comment)
] @comment.outer
`;
