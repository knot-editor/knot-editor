// Shell-form RUN, CMD, and ENTRYPOINT commands and RUN heredocs are shell.
// Each line of a command continued with a backslash is injected on its own.
export const dockerfile = String.raw`
((shell_command
  (shell_fragment) @injection.content)
  (#set! injection.language "shellscript"))

((run_instruction
  (heredoc_block) @injection.content)
  (#set! injection.language "shellscript")
  (#set! injection.include-children))
`;
