// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
// An element indents its content between its tags, and its end tag outdents
// to the start tag. The root html element doesn't indent, since pages write
// head and body at the left margin. Void elements such as <br> have no end
// tag, so they open nothing. Script and style elements aren't elements to the grammar,
// so their bodies keep the indentation of the tag.
export const html = String.raw`
((element
  (start_tag
    (tag_name) @_not_void_element))
  (#not-any-of? @_not_void_element
    "html" "area" "base" "basefont" "bgsound" "br" "col" "command" "embed" "frame" "hr" "image" "img"
    "input" "isindex" "keygen" "link" "menuitem" "meta" "nextid" "param" "source" "track" "wbr")) @indent.begin

; A start tag indents the line after it even before its element is closed or
; holds anything, so Enter after an open tag indents.
(
  ((start_tag
    (tag_name) @_not_void_element) @indent.begin)
  (#not-any-of? @_not_void_element
    "html" "area" "base" "basefont" "bgsound" "br" "col" "command" "embed" "frame" "hr" "image" "img"
    "input" "isindex" "keygen" "link" "menuitem" "meta" "nextid" "param" "source" "track" "wbr")
  (#set! indent.immediate)
)

(element
  (end_tag
    ">" @indent.end))

(element
  (end_tag) @indent.branch)

(comment) @indent.auto
`;
