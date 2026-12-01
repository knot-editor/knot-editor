// Adapted from nvim-treesitter (Apache-2.0); see extensions/@knot/LICENSE-APACHE.
export const highlights = String.raw`
;; XML declaration

"xml" @keyword

[ "version" "encoding" "standalone" ] @property

(EncName) @string.special

(VersionNum) @number

[ "yes" "no" ] @boolean

;; Processing instructions

(PI (PITarget) @keyword.directive)

;; Element declaration

(elementdecl
  "ELEMENT" @keyword
  (Name) @tag)

(contentspec
  (_ (Name) @property))

"#PCDATA" @type.builtin

[ "EMPTY" "ANY" ] @string.special.symbol

[ "*" "?" "+" ] @operator

;; Entity declaration

(GEDecl
  "ENTITY" @keyword
  (Name) @constant)

(GEDecl (EntityValue) @string)

(NDataDecl
  "NDATA" @keyword
  (Name) @label)

;; Parsed entity declaration

(PEDecl
  "ENTITY" @keyword
  "%" @operator
  (Name) @constant)

(PEDecl (EntityValue) @string)

;; Notation declaration

(NotationDecl
  "NOTATION" @keyword
  (Name) @constant)

(NotationDecl
  (ExternalID
    (SystemLiteral (URI) @string.special)))

;; Attlist declaration

(AttlistDecl
  "ATTLIST" @keyword
  (Name) @tag)

(AttDef (Name) @property)

(AttDef (Enumeration (Nmtoken) @string))

(DefaultDecl (AttValue) @string)

[
  (StringType)
  (TokenizedType)
] @type.builtin

(NotationType "NOTATION" @type.builtin)

[
  "#REQUIRED"
  "#IMPLIED"
  "#FIXED"
] @attribute

;; Entities

(EntityRef) @constant

((EntityRef) @constant.builtin
 (#any-of? @constant.builtin
   "&amp;" "&lt;" "&gt;" "&quot;" "&apos;"))

(CharRef) @constant

(PEReference) @constant

;; External references

[ "PUBLIC" "SYSTEM" ] @keyword

(PubidLiteral) @string.special

(SystemLiteral (URI) @string.special.url)

;; Processing instructions

(XmlModelPI "xml-model" @keyword.directive)

(StyleSheetPI "xml-stylesheet" @keyword.directive)

(PseudoAtt (Name) @tag.attribute)

(PseudoAtt (PseudoAttValue) @string)

;; Doctype declaration

(doctypedecl "DOCTYPE" @keyword)

(doctypedecl (Name) @type)

;; Tags

(STag (Name) @tag)

(ETag (Name) @tag)

(EmptyElemTag (Name) @tag)

;; Attributes

(Attribute (Name) @tag.attribute)

(Attribute (AttValue) @string)

;; Delimiters & punctuation

[
  "<" ">"
  "</" "/>"
] @tag.delimiter

[
  "<?" "?>"
  "<!" "]]>"
] @punctuation.delimiter

[ "(" ")" "[" "]" ] @punctuation.bracket

[ "\"" "'" ] @punctuation.delimiter

[ "," "|" "=" ] @operator

;; CDATA

(CDSect
  (CDStart) @punctuation.delimiter
  (CData) @markup.raw
  "]]>" @punctuation.delimiter)

(Comment) @comment
`;

// Nodes whose lines fold: elements, comments, and CDATA sections.
export const folds = String.raw`
[
  (element)
  (Comment)
  (CDSect)
] @fold
`;

// A multi-line element indents the lines inside it and its end tag takes a
// level back; a self-closing tag split over lines does the same with its
// attributes and "/>".
export const indents = String.raw`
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
`;
