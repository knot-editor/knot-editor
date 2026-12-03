// Recipes and $(shell ...) calls run shell commands.
export const make = String.raw`
((shell_text) @injection.content
  (#set! injection.language "shellscript"))

((shell_command) @injection.content
  (#set! injection.language "shellscript"))
`;
