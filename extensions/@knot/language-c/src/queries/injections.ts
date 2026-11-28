// Injection queries for the injected languages Knot bundles. Adapted from
// nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE. Patterns
// that need `#offset!`, `injection.combined`, or a language without a bundled
// grammar are left out.

export const cpp = String.raw`
; R"json(...)json"
(raw_string_literal
  delimiter: (raw_string_delimiter) @injection.language
  (raw_string_content) @injection.content)
`;
