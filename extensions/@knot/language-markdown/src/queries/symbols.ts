// Definitions the outline lists, in the tree-sitter tags convention: each
// heading, named by its text. An ATX heading's section holds the sections
// below it, so those headings nest by level. A setext heading is a block of
// the section around it and holds nothing.
export const markdown = String.raw`
(section . (atx_heading heading_content: (inline) @name)) @definition.heading
(setext_heading (paragraph (inline) @name)) @definition.heading
`;
