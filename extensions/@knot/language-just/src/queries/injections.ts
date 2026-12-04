// Each text run of a recipe line and each backtick command is shell, since
// `injection.combined` isn't supported. A recipe that starts with a
// shebang is the interpreter it names where Knot ships that language.
export const just = String.raw`
(recipe_body
  !shebang
  (recipe_line
    (text) @injection.content)
  (#set! injection.language "shellscript"))

((external_command
  (command_body) @injection.content)
  (#set! injection.language "shellscript"))

((recipe_body
  (shebang
    (language) @_lang)
  (#any-of? @_lang "bash" "sh" "zsh")) @injection.content
  (#set! injection.language "shellscript")
  (#set! injection.include-children))

((recipe_body
  (shebang
    (language) @_lang)
  (#any-of? @_lang "python" "python3" "uv")) @injection.content
  (#set! injection.language "python")
  (#set! injection.include-children))

((recipe_body
  (shebang
    (language) @_lang)
  (#any-of? @_lang "node" "nodejs")) @injection.content
  (#set! injection.language "javascript")
  (#set! injection.include-children))
`;
