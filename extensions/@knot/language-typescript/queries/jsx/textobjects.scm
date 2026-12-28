; Adapted from nvim-treesitter-textobjects (Apache-2.0); see
; extensions/@knot/LICENSE-APACHE. Its `#make-range!` ranges become several
; nodes captured under one name, which span from the first to the last: a
; body's contents run from its first named child to its last, and a
; parameter's outer range takes the comma before it, or after it for the
; first one.
; Knot's own `@tag` objects for JSX: an element is a tag with its contents,
; which run from its first child to its last.
(jsx_element) @tag.outer
(jsx_self_closing_element) @tag.outer
(jsx_element
  open_tag: (_) . (_) @tag.inner (_)? @tag.inner . close_tag: (_)) @tag.outer
