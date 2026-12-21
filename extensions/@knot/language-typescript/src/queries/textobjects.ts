// Adapted from nvim-treesitter-textobjects (Apache-2.0); see
// extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
// nodes captured under one name, which span from the first to the last: a
// body's contents run from its first named child to its last, and a
// parameter's outer range takes the comma before it, or after it for the
// first one.

/** `node` as an outer object, with the contents of its brace-delimited body
 * in `field` as the inner one. */
const body = (node: string, field: string, list: string, object: string) => `
(${node}) @${object}.outer
(${node}
  ${field}: (${list}
    "{" . (_) @${object}.inner (_)? @${object}.inner . "}")) @${object}.outer`;

const parameters = (lists: string[]) => lists.map((list) => `
(${list} "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(${list} . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)`).join("");

export const ecma = String.raw`
${body("function_declaration", "body", "statement_block", "function")}
${body("generator_function_declaration", "body", "statement_block", "function")}
${body("function_expression", "body", "statement_block", "function")}
${body("generator_function", "body", "statement_block", "function")}
${body("method_definition", "body", "statement_block", "function")}
${body("arrow_function", "body", "statement_block", "function")}
(arrow_function body: (expression) @function.inner) @function.outer

${body("class_declaration", "body", "class_body", "class")}
${body("class", "body", "class_body", "class")}
${parameters(["formal_parameters", "arguments"])}

(comment) @comment.outer
`;

export const typescript = String.raw`
(function_signature) @function.outer
(method_signature) @function.outer
(abstract_method_signature) @function.outer

${body("abstract_class_declaration", "body", "class_body", "class")}
${body("interface_declaration", "body", "interface_body", "class")}
${body("enum_declaration", "body", "enum_body", "class")}
${parameters(["type_parameters", "type_arguments"])}
`;

// Knot's own `@tag` objects for JSX: an element is a tag with its contents,
// which run from its first child to its last.
export const jsx = String.raw`
(jsx_element) @tag.outer
(jsx_self_closing_element) @tag.outer
(jsx_element
  open_tag: (_) . (_) @tag.inner (_)? @tag.inner . close_tag: (_)) @tag.outer
`;
