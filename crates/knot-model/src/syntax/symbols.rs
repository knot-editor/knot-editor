//! Document symbols from a language's `symbols` query.
//!
//! The query follows the tree-sitter tags convention: a node captured as
//! `@definition.<kind>` is a symbol and its `@name` capture is the name.
//! Other captures, such as `@reference.*`, are ignored. A symbol nests under
//! the nearest symbol whose node contains it. Only the buffer's own language
//! contributes, not injected layers.

use std::ops::Range;

use tree_sitter::{Language, Query, QueryCursor};

use super::{StreamingIterator, SyntaxLanguageError, SyntaxQuery, SyntaxState, clamp};
use knot_core::buffer::TextSnapshot;

/// What a symbol is. The list covers the symbol kinds of language servers and
/// the tags kinds without an equivalent, plus what non-code languages need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    File,
    Module,
    Namespace,
    Package,
    Class,
    Method,
    Property,
    Field,
    Constructor,
    Enum,
    Interface,
    Function,
    Variable,
    Constant,
    String,
    Number,
    Boolean,
    Array,
    Object,
    Key,
    Null,
    EnumMember,
    Struct,
    Event,
    Operator,
    TypeParameter,
    Type,
    Macro,
    Implementation,
    Heading,
    Table,
}

impl SymbolKind {
    /// Every kind, in declaration order.
    pub const ALL: [SymbolKind; 31] = [
        Self::File,
        Self::Module,
        Self::Namespace,
        Self::Package,
        Self::Class,
        Self::Method,
        Self::Property,
        Self::Field,
        Self::Constructor,
        Self::Enum,
        Self::Interface,
        Self::Function,
        Self::Variable,
        Self::Constant,
        Self::String,
        Self::Number,
        Self::Boolean,
        Self::Array,
        Self::Object,
        Self::Key,
        Self::Null,
        Self::EnumMember,
        Self::Struct,
        Self::Event,
        Self::Operator,
        Self::TypeParameter,
        Self::Type,
        Self::Macro,
        Self::Implementation,
        Self::Heading,
        Self::Table,
    ];

    /// The kind's name in queries and the extension API.
    pub fn name(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Module => "module",
            Self::Namespace => "namespace",
            Self::Package => "package",
            Self::Class => "class",
            Self::Method => "method",
            Self::Property => "property",
            Self::Field => "field",
            Self::Constructor => "constructor",
            Self::Enum => "enum",
            Self::Interface => "interface",
            Self::Function => "function",
            Self::Variable => "variable",
            Self::Constant => "constant",
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Array => "array",
            Self::Object => "object",
            Self::Key => "key",
            Self::Null => "null",
            Self::EnumMember => "enum-member",
            Self::Struct => "struct",
            Self::Event => "event",
            Self::Operator => "operator",
            Self::TypeParameter => "type-parameter",
            Self::Type => "type",
            Self::Macro => "macro",
            Self::Implementation => "implementation",
            Self::Heading => "heading",
            Self::Table => "table",
        }
    }

    /// The kind a query or extension names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The name of the icon that paints this kind.
    pub fn icon(self) -> String {
        format!("symbol.{}", self.name())
    }
}

/// A named definition in a document, shaped like a language server's document
/// symbol. Ranges are byte ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentSymbol {
    pub name: String,
    pub kind: SymbolKind,
    /// The whole definition.
    pub range: Range<usize>,
    /// The name within it.
    pub name_range: Range<usize>,
    pub children: Vec<DocumentSymbol>,
}

/// A compiled `symbols` query.
pub struct SymbolQuery {
    query: Query,
    name: u32,
    /// Each capture's kind, indexed by capture index; `None` for captures
    /// that are not definitions.
    kinds: Vec<Option<SymbolKind>>,
}

impl SymbolQuery {
    /// Compile `source` against `grammar`; `None` when it has no patterns.
    pub(super) fn new(
        grammar: &Language,
        source: &str,
    ) -> Result<Option<Self>, SyntaxLanguageError> {
        let invalid = |message: String, row, column| SyntaxLanguageError::InvalidQuery {
            query: SyntaxQuery::Symbols,
            message,
            row,
            column,
        };
        let query = Query::new(grammar, source)
            .map_err(|error| invalid(error.message, error.row, error.column))?;
        let kinds = query
            .capture_names()
            .iter()
            .map(|name| match name.strip_prefix("definition.") {
                Some(kind) => SymbolKind::from_name(kind)
                    .map(Some)
                    .ok_or_else(|| invalid(format!("unknown symbol kind `{kind}`"), 0, 0)),
                None => Ok(None),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let Some(name) = query.capture_index_for_name("name") else {
            return Ok(None);
        };
        Ok((query.pattern_count() > 0).then_some(Self { query, name, kinds }))
    }
}

impl SyntaxState {
    /// The symbols the buffer's own language's `symbols` query captures,
    /// nested by containment and in document order. A windowed state, which
    /// parses only part of the text, has none.
    pub fn symbols(&self, text: &TextSnapshot) -> Vec<DocumentSymbol> {
        let layer = &self.root;
        let (Some(symbols), Some(tree), None) =
            (&layer.language.symbols, &layer.tree, &self.window)
        else {
            return Vec::new();
        };
        let mut cursor = QueryCursor::new();
        let node_text = |node: tree_sitter::Node| {
            text.chunks(clamp(node.byte_range(), text))
                .map(str::as_bytes)
        };
        let mut flat = Vec::new();
        let mut matches = cursor.matches(&symbols.query, tree.root_node(), node_text);
        while let Some(found) = matches.next() {
            let name = found
                .captures()
                .iter()
                .find(|capture| capture.index == symbols.name);
            let definition = found.captures().iter().find_map(|capture| {
                symbols.kinds[capture.index as usize].map(|kind| (capture.node, kind))
            });
            if let (Some(name), Some((node, kind))) = (name, definition) {
                let name_range = clamp(name.node.byte_range(), text);
                flat.push(DocumentSymbol {
                    name: text.read_range(name_range.clone()),
                    kind,
                    range: clamp(node.byte_range(), text),
                    name_range,
                    children: Vec::new(),
                });
            }
        }
        nest(flat)
    }
}

/// Nest `flat` by containment: a symbol goes under the nearest earlier symbol
/// whose range holds it. Equal ranges keep the first as the parent.
fn nest(mut flat: Vec<DocumentSymbol>) -> Vec<DocumentSymbol> {
    flat.sort_by(|a, b| {
        a.range
            .start
            .cmp(&b.range.start)
            .then(b.range.end.cmp(&a.range.end))
    });
    let mut roots: Vec<DocumentSymbol> = Vec::new();
    // The chain of open symbols, outermost first.
    let mut open: Vec<DocumentSymbol> = Vec::new();
    for symbol in flat {
        while let Some(top) = open.last() {
            if symbol.range.start >= top.range.end || (symbol.range.end > top.range.end) {
                let closed = open.pop().expect("an open symbol");
                match open.last_mut() {
                    Some(parent) => parent.children.push(closed),
                    None => roots.push(closed),
                }
            } else {
                break;
            }
        }
        open.push(symbol);
    }
    while let Some(closed) = open.pop() {
        match open.last_mut() {
            Some(parent) => parent.children.push(closed),
            None => roots.push(closed),
        }
    }
    roots
}
