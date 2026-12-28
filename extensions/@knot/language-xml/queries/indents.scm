; A multi-line element indents the lines inside it and its end tag takes a
; level back; a self-closing tag split over lines does the same with its
; attributes and "/>".
[
  (element)
  (EmptyElemTag)
] @indent.begin

[
  (ETag)
  "/>"
] @indent.branch

(Comment) @indent.auto

(CDSect) @indent.ignore
