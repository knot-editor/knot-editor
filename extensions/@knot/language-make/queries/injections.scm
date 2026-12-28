; Recipes and $(shell ...) calls run shell commands.
((shell_text) @injection.content
  (#set! injection.language "shellscript"))

((shell_command) @injection.content
  (#set! injection.language "shellscript"))
