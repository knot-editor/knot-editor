//! Native syntax highlighting and indentation: compiled-in grammars,
//! per-buffer incremental parse state, visible-range highlight queries, and
//! line indentation from `indents` queries.
//!
//! A `SyntaxLanguage` pairs a grammar with its compiled highlight,
//! injection, and optional indent queries. A `SyntaxState` keeps a tree of parse layers per
//! buffer: the buffer's own language at the root, and beneath it every region
//! an injection query hands to another language, such as a Markdown code
//! fence or an HTML `<script>` element, nested as deeply as the queries
//! produce. Every committed primitive edit edits each affected layer's tree,
//! so node positions always describe the current text even before a reparse.
//! After a commit the foreground reparses within a small budget; a parse that
//! runs out of budget continues as a `BackgroundParse` over a `TextSnapshot`
//! while highlights keep coming from the edited previous layers. A commit
//! cancels a running reparse, so the next one starts from the current text; a
//! first parse instead runs on and its result is rebased over the edits
//! committed while it ran. A result for a replaced state is rejected, so a
//! tree is never applied to text it did not see. Dropping a state cancels its
//! running parse. A parse that nests a syntax error too deeply is rejected
//! too, and the layer keeps its edited previous tree.
//!
//! The root layer parses either the whole text or a window of it, spans its
//! owner picks around what editors show; text outside the window behaves as
//! text without syntax.
//!
//! A reparse runs a layer's injection query again only where an edit or the
//! reparse changed that layer; injections elsewhere keep their trees. An
//! injection found again where a stale one of the same language was reuses
//! its tree, so typing inside a code fence reparses incrementally.
//!
//! Highlights follow nvim-treesitter's precedence, since its queries are the
//! ones Knot adapts: captures paint in query-cursor order, so a later pattern
//! overrides an earlier one on the same node and an inner node overrides its
//! ancestors, and a pattern's `(#set! priority N)` (default 100) orders it
//! before or after every pattern of another priority. An injected layer
//! paints over the layer that hosts it.

pub mod brackets;
pub mod fold;
pub mod grammars;
pub mod indent;
pub mod selection;
pub mod symbols;
pub mod textobjects;

use std::{
    ops::{ControlFlow, Range},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tree_sitter::{
    InputEdit, Language, Node, ParseOptions, Parser, Point, Query, QueryCursor, Range as TreeRange,
    StreamingIterator, Tree,
};

use knot_core::buffer::{BufferEdit, TextPoint, TextSnapshot};

use crate::editing::{EditingConfiguration, SyntaxFamily};
use crate::theme::Highlight;

/// How long a commit may spend reparsing on the foreground before the parse
/// continues in the background.
pub const FOREGROUND_BUDGET: Duration = Duration::from_millis(1);

/// Priority of a pattern without a `priority` property, as in Neovim.
const DEFAULT_PRIORITY: u32 = 100;

/// How deeply injections nest, so a query that injects a region into its own
/// language cannot recurse without bound.
const MAX_INJECTION_DEPTH: usize = 8;

/// How many edits a layer collects before its injections catch up with them.
const MAX_PENDING_EDITS: usize = 64;

/// How deeply a parse may nest the nodes holding a syntax error. Some
/// grammars recover from one stray token by nesting the rest of the text a
/// level per item, and every query walks that depth, so a deeper parse is
/// rejected and the layer keeps its edited previous tree.
const MAX_ERROR_DEPTH: usize = 1_000;

/// Issues the identity that matches a background result to the parse that
/// started it.
static NEXT_PARSE: AtomicU64 = AtomicU64::new(1);

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// Resolves a language name as an injection query gives it. Returning the
/// same `Arc` for a name lets an injection found again reuse its tree.
pub type LanguageResolver = Arc<dyn Fn(&str) -> Option<Arc<SyntaxLanguage>> + Send + Sync>;

/// A grammar and the queries that highlight and indent it.
pub struct SyntaxLanguage {
    grammar: Language,
    highlights: Query,
    /// The highlight each capture resolves to, indexed by capture index.
    capture_highlights: Vec<Option<Highlight>>,
    /// The syntax family each capture names, by capture index: `string` or
    /// `comment`, or a dotted child of either.
    capture_families: Vec<Option<SyntaxFamily>>,
    /// Indexed by pattern index.
    pattern_priorities: Vec<u32>,
    injections: Query,
    /// The `@injection.content` capture index.
    injection_content: Option<u32>,
    /// The `@injection.language` capture index.
    injection_language: Option<u32>,
    /// Indexed by injection pattern index.
    injection_patterns: Vec<InjectionPattern>,
    /// The editing data of the registration this language compiled from.
    editing: Arc<EditingConfiguration>,
    /// The registered language ID; empty for a language built without one.
    id: Box<str>,
    /// `None` when the language registers no indent query.
    indents: Option<indent::IndentQuery>,
    /// `None` when the language registers no folds query.
    folds: Option<fold::FoldQuery>,
    /// `None` when the language registers no symbols query.
    symbols: Option<symbols::SymbolQuery>,
    /// `None` when the language registers no textobjects query.
    textobjects: Option<textobjects::TextObjectQuery>,
}

struct InjectionPattern {
    /// The language a `(#set! injection.language "…")` names.
    language: Option<Box<str>>,
    /// Whether `(#set! injection.include-children)` injects the content
    /// nodes' named children too, rather than only the text between them.
    include_children: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxQuery {
    Highlights,
    Injections,
    Indents,
    Folds,
    Symbols,
    TextObjects,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyntaxLanguageError {
    UnknownGrammar,
    /// `query` failed to compile at 0-indexed `row` and `column`.
    InvalidQuery {
        query: SyntaxQuery,
        message: String,
        row: usize,
        column: usize,
    },
}

impl SyntaxLanguage {
    /// Compile `highlights` and `injections` against the grammar named
    /// `grammar`.
    pub fn new(
        grammar: &str,
        highlights: &str,
        injections: &str,
    ) -> Result<Self, SyntaxLanguageError> {
        let grammar = grammars::grammar(grammar).ok_or(SyntaxLanguageError::UnknownGrammar)?;
        let compile = |query, source| {
            Query::new(&grammar, source).map_err(|error| SyntaxLanguageError::InvalidQuery {
                query,
                message: error.message,
                row: error.row,
                column: error.column,
            })
        };
        let highlights = compile(SyntaxQuery::Highlights, highlights)?;
        let injections = compile(SyntaxQuery::Injections, injections)?;
        let property = |query: &Query, pattern, key| {
            query
                .property_settings(pattern)
                .iter()
                .find(|property| &*property.key == key)
                .map(|property| property.value.clone())
        };
        let capture_highlights = highlights
            .capture_names()
            .iter()
            .map(|name| Highlight::resolve(name))
            .collect();
        let capture_families = highlights
            .capture_names()
            .iter()
            .map(|name| {
                let root = name.split('.').next().unwrap_or(name);
                match root {
                    "string" => Some(SyntaxFamily::String),
                    "comment" => Some(SyntaxFamily::Comment),
                    _ => None,
                }
            })
            .collect();
        let pattern_priorities = (0..highlights.pattern_count())
            .map(|pattern| {
                property(&highlights, pattern, "priority")
                    .flatten()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(DEFAULT_PRIORITY)
            })
            .collect();
        let injection_patterns = (0..injections.pattern_count())
            .map(|pattern| InjectionPattern {
                language: property(&injections, pattern, "injection.language").flatten(),
                include_children: property(&injections, pattern, "injection.include-children")
                    .is_some(),
            })
            .collect();
        Ok(Self {
            grammar,
            highlights,
            capture_highlights,
            capture_families,
            pattern_priorities,
            injection_content: injections.capture_index_for_name("injection.content"),
            injection_language: injections.capture_index_for_name("injection.language"),
            injections,
            injection_patterns,
            editing: Default::default(),
            id: Box::default(),
            indents: None,
            folds: None,
            symbols: None,
            textobjects: None,
        })
    }

    /// This language with an indent query, compiled from `source`; an empty
    /// query leaves it without one.
    pub fn with_indents(self, source: &str) -> Result<Self, SyntaxLanguageError> {
        Ok(Self {
            indents: indent::IndentQuery::new(&self.grammar, source)?,
            ..self
        })
    }

    /// This language with a folds query, compiled from `source`; an empty
    /// query leaves it without one.
    pub fn with_folds(self, source: &str) -> Result<Self, SyntaxLanguageError> {
        Ok(Self {
            folds: fold::FoldQuery::new(&self.grammar, source)?,
            ..self
        })
    }

    /// This language with a symbols query, compiled from `source`; an empty
    /// query leaves it without one.
    pub fn with_symbols(self, source: &str) -> Result<Self, SyntaxLanguageError> {
        Ok(Self {
            symbols: symbols::SymbolQuery::new(&self.grammar, source)?,
            ..self
        })
    }

    /// This language with a textobjects query, compiled from `source`; an
    /// empty query leaves it without one.
    pub fn with_textobjects(self, source: &str) -> Result<Self, SyntaxLanguageError> {
        Ok(Self {
            textobjects: textobjects::TextObjectQuery::new(&self.grammar, source)?,
            ..self
        })
    }

    /// This language with a registration's editing data.
    pub fn with_editing(self, editing: EditingConfiguration) -> Self {
        Self {
            editing: Arc::new(editing),
            ..self
        }
    }

    /// This language under the registered language ID `id`.
    pub fn with_id(self, id: &str) -> Self {
        Self {
            id: id.into(),
            ..self
        }
    }

    /// The registered language ID; empty when the language has none.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn editing(&self) -> &Arc<EditingConfiguration> {
        &self.editing
    }

    /// Whether the injection query can hand regions to other languages, so
    /// its highlights depend on which languages are registered.
    pub fn can_inject(&self) -> bool {
        self.injections.pattern_count() > 0
    }
}

/// One buffer's parse layers and the parse that keeps them current.
pub struct SyntaxState {
    /// The buffer's own language, edited forward to the current text.
    root: Arc<Layer>,
    resolver: LanguageResolver,
    parser: Parser,
    /// Ranges of the current text that edits touched since `root` was last a
    /// parse of the text, where injections must be found again.
    edited: Vec<Range<usize>>,
    /// The spans the root layer parses, edited forward; `None` for the
    /// whole text.
    window: Option<Vec<TreeRange>>,
    /// Whether the last parse saw the current text: `root` parses it, or
    /// keeps an edited parse of older text where the parse was rejected
    /// (see [`MAX_ERROR_DEPTH`]).
    current: bool,
    /// The budget the last foreground attempt ran out of. Further attempts
    /// would fail the same way, so parsing goes straight to the background
    /// until a background parse takes less than that budget.
    overran: Option<Duration>,
    /// Changes whenever the highlights may have changed, and is never shared
    /// with another state, so a view's cache cannot outlive a replacement.
    generation: u64,
    background: Option<RunningParse>,
    /// The layers the last accepted parse replaced, until the caller takes
    /// them to free off the foreground.
    replaced: Option<DiscardedLayers>,
}

/// Layers a parse replaced. Freeing them takes milliseconds in a large
/// document, so whoever takes them drops them off the foreground.
pub struct DiscardedLayers(#[expect(dead_code, reason = "held only to be dropped")] Arc<Layer>);

/// A parse tree over the whole text or over the ranges an injection hands to
/// another language, and the layers injected into it.
#[derive(Clone)]
struct Layer {
    language: Arc<SyntaxLanguage>,
    /// The span of the nodes the injection matched, edited forward; an edit
    /// touching it finds the injection again. Unused for the root.
    host: Range<usize>,
    /// `None` until the first parse.
    tree: Option<Tree>,
    injections: Vec<Arc<Layer>>,
    /// The edits applied to this layer, from the `base`th, that some
    /// injection has not applied yet. Editing a layer leaves its injections
    /// alone, so an edit costs the same however many it has; each catches up
    /// when something reads or reparses it.
    edits: Vec<InputEdit>,
    base: usize,
    /// How many of the parent's edits, counting from its first, this layer
    /// has applied.
    applied: usize,
}

/// An injection a query found, before its layer is parsed.
struct FoundInjection {
    language: Arc<SyntaxLanguage>,
    host: Range<usize>,
    ranges: Vec<TreeRange>,
}

/// What every layer of one parse shares.
struct LayerParse<'a> {
    parser: &'a mut Parser,
    text: &'a TextSnapshot,
    resolver: &'a LanguageResolver,
    stop: Stop<'a>,
}

/// When a parse gives up.
enum Stop<'a> {
    At(Instant),
    When(&'a AtomicBool),
}

impl Stop<'_> {
    fn reached(&self) -> bool {
        match self {
            Self::At(deadline) => Instant::now() >= *deadline,
            Self::When(cancelled) => cancelled.load(Ordering::Relaxed),
        }
    }
}

/// A span of the text a windowed root layer parses, with the line and column
/// of each end. An `end` of `None` runs to the end of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSpan {
    pub start: (usize, TextPoint),
    pub end: Option<(usize, TextPoint)>,
}

/// A started `BackgroundParse`, as its state tracks it.
struct RunningParse {
    id: u64,
    cancelled: Arc<AtomicBool>,
    /// Whether it reparses an earlier tree, rather than parsing for the
    /// first time.
    reparse: bool,
    /// The edits committed since the parse took its snapshot.
    pending: Vec<InputEdit>,
}

/// A parse to run off the foreground. `Send`, and independent of the state
/// that started it except for cancellation when that state is dropped.
pub struct BackgroundParse {
    id: u64,
    root: Arc<Layer>,
    /// The root layer's window; empty for the whole text.
    window: Vec<TreeRange>,
    edited: Vec<Range<usize>>,
    resolver: LanguageResolver,
    text: TextSnapshot,
    cancelled: Arc<AtomicBool>,
}

/// The result of a `BackgroundParse`.
pub struct ParsedTree {
    id: u64,
    root: Arc<Layer>,
    /// How long the parse ran.
    took: Duration,
}

impl SyntaxState {
    /// A state with no tree yet; the first parse builds one. Injections name
    /// their languages through `resolver`.
    pub fn new(language: Arc<SyntaxLanguage>, resolver: LanguageResolver) -> Self {
        Self {
            root: Arc::new(Layer::new(language, 0..usize::MAX)),
            resolver,
            parser: Parser::new(),
            edited: Vec::new(),
            window: None,
            current: false,
            overran: None,
            generation: next_generation(),
            background: None,
            replaced: None,
        }
    }

    /// A state over the same language and resolver with no tree yet, for
    /// text that replaces the old one wholesale.
    pub fn restarted(&self) -> Self {
        Self::new(Arc::clone(&self.root.language), Arc::clone(&self.resolver))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The buffer's own language.
    pub fn language(&self) -> &Arc<SyntaxLanguage> {
        &self.root.language
    }

    /// The language of the deepest layer that parses the text at `offset`,
    /// such as a code fence's language inside Markdown.
    pub fn language_at(&self, offset: usize) -> Arc<SyntaxLanguage> {
        Arc::clone(&self.layer_at(offset).language)
    }

    /// The byte spans a windowed root layer parses, the last ending at
    /// `usize::MAX` when it runs to the end of the text; `None` when it
    /// parses the whole text.
    pub fn window(&self) -> Option<Vec<Range<usize>>> {
        self.window.as_ref().map(|window| {
            window
                .iter()
                .map(|range| {
                    let end = if range.end_byte == TEXT_END.0 {
                        usize::MAX
                    } else {
                        range.end_byte
                    };
                    range.start_byte..end
                })
                .collect()
        })
    }

    /// Parse only `window`, sorted and disjoint spans, or the whole text with
    /// `None`. A different window cancels a running parse and leaves the
    /// layers behind until the next parse; the old tree stays until then, and
    /// that parse reuses what of it the new window keeps.
    pub fn set_window(&mut self, window: Option<Vec<WindowSpan>>) {
        let window = window.map(|spans| spans.iter().map(window_range).collect::<Vec<_>>());
        if window == self.window {
            return;
        }
        self.window = window;
        if let Some(running) = self.background.take() {
            running.cancelled.store(true, Ordering::Relaxed);
        }
        self.overran = None;
        self.current = false;
    }

    /// How many nodes the root layer's tree holds, for a test of its memory.
    #[cfg(any(test, feature = "test-support"))]
    pub fn root_tree_nodes(&self) -> usize {
        self.root
            .tree
            .as_ref()
            .map_or(0, |tree| tree.root_node().descendant_count())
    }

    /// Whether the root layer parses only a window of the text.
    pub fn is_windowed(&self) -> bool {
        self.window.is_some()
    }

    /// The deepest layer that parses the text at `offset`, or `None` outside
    /// the root's parsed text, which behaves as text with no syntax.
    fn parsed_layer_at(&self, offset: usize) -> Option<Arc<Layer>> {
        self.root.parses(offset).then(|| self.layer_at(offset))
    }

    /// The deepest layer that parses the text at `offset`, up to date with
    /// the edits.
    fn layer_at(&self, offset: usize) -> Arc<Layer> {
        let mut layer = Arc::clone(&self.root);
        while let Some(injection) = layer.injection_at(offset) {
            layer = injection;
        }
        layer
    }

    /// How `row` of `text` indents, from the indent query of the deepest
    /// layer at its first non-blank byte, with `indent` columns per level and
    /// `tab` per tab stop. `None` when that layer's language has no indent
    /// query.
    pub fn line_indent(
        &self,
        text: &TextSnapshot,
        lines: &dyn indent::LineSource,
        row: usize,
        indent: usize,
        tab: usize,
    ) -> Option<indent::LineIndent> {
        self.indent_row(text, &indent::Lines::new(lines, indent, tab), row)
    }

    /// Whether typing up to byte `caret` of `row` completed a closing or
    /// branching node at the start of the row's content, by the indent query
    /// of the deepest layer there.
    pub fn closes_line(
        &self,
        text: &TextSnapshot,
        lines: &dyn indent::LineSource,
        row: usize,
        caret: usize,
    ) -> bool {
        let line = lines.line(row);
        let Some(layer) =
            self.parsed_layer_at(lines.line_start(row) + indent::leading_whitespace(&line))
        else {
            return false;
        };
        let (Some(query), Some(tree)) = (layer.language.indents.as_ref(), layer.tree.as_ref())
        else {
            return false;
        };
        indent::closes(
            tree,
            query,
            text,
            &indent::Lines::new(lines, 1, 1),
            row,
            caret,
        )
    }

    /// The rows of `rows` whose indentation changes, with their new columns
    /// at `indent` columns per level and `tab` per tab stop. Each row is indented as
    /// though the rows before it already were; a row whose layer has no
    /// indent query, or that holds only whitespace among several rows, is
    /// left as it is.
    pub fn reindent(
        &self,
        text: &TextSnapshot,
        lines: &dyn indent::LineSource,
        rows: Range<usize>,
        indent: usize,
        tab: usize,
    ) -> Vec<(usize, usize)> {
        let mut indented = indent::Lines::new(lines, indent, tab);
        indent::reindent(&mut indented, rows, |lines, row| {
            self.indent_row(text, lines, row)
        })
    }

    fn indent_row(
        &self,
        text: &TextSnapshot,
        lines: &indent::Lines,
        row: usize,
    ) -> Option<indent::LineIndent> {
        let line = lines.line(row);
        let offset = lines.line_start(row) + indent::leading_whitespace(&line);
        let layer = self.parsed_layer_at(offset)?;
        let query = layer.language.indents.as_ref()?;
        let tree = layer.tree.as_ref()?;
        let injected = !Arc::ptr_eq(&layer, &self.root);
        let brackets = &layer.language.editing.brackets;
        Some(indent::evaluate(
            tree, query, brackets, text, lines, row, injected,
        ))
    }

    /// The syntax family a caret at `offset` is inside, from the highlight
    /// captures of the layer holding the text before it. A string contains
    /// only offsets strictly inside it; a comment also contains its end,
    /// unless it ends with the language's block comment closer, so a caret at
    /// the end of a line comment is inside it.
    pub fn family_at(&self, text: &TextSnapshot, offset: usize) -> Option<SyntaxFamily> {
        if offset == 0 || offset > text.len() {
            return None;
        }
        let layer = self.parsed_layer_at(offset - 1)?;
        let tree = layer.tree.as_ref()?;
        let language = &*layer.language;
        let block_close = language
            .editing
            .block_comment
            .as_ref()
            .map(|(_, close)| close.as_str());
        let mut cursor = QueryCursor::new();
        cursor.set_byte_range(offset - 1..offset);
        let node_text = |node: Node| {
            text.chunks(clamp(node.byte_range(), text))
                .map(str::as_bytes)
        };
        let mut captures = cursor.captures(&language.highlights, tree.root_node(), node_text);
        let mut found = None;
        while let Some((matched, index)) = captures.next() {
            let capture = matched.captures()[*index];
            let Some(family) = language.capture_families[capture.index as usize] else {
                continue;
            };
            let node = clamp(capture.node.byte_range(), text);
            // The comment's last line, read from a character boundary.
            let last_line = || {
                let column = capture.node.end_position().column;
                text.read_range(node.start.max(node.end.saturating_sub(column))..node.end)
            };
            let inside = node.start < offset
                && (offset < node.end
                    || (family == SyntaxFamily::Comment
                        && offset == node.end
                        && !block_close.is_some_and(|close| last_line().ends_with(close))));
            if inside {
                found = Some(family);
            }
        }
        found
    }

    /// Whether the last parse saw the current text, so another would change
    /// nothing. A layer whose parse was rejected keeps its edited older tree.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// Whether the tree lags the text and no background parse is running,
    /// so a parse would make progress.
    pub fn needs_parse(&self) -> bool {
        !self.current && self.background.is_none()
    }

    /// Apply committed primitive edits, in log order, to the layers and to
    /// the running background parse's pending edits. A running reparse of an
    /// earlier tree is cancelled, so the next parse starts from the current
    /// text; a first parse keeps running and is rebased over them.
    pub fn edit(&mut self, edits: &[BufferEdit]) {
        if !edits.is_empty()
            && let Some(running) = self.background.take_if(|running| running.reparse)
        {
            running.cancelled.store(true, Ordering::Relaxed);
        }
        for edit in edits {
            let edit = input_edit(edit);
            for range in self.window.iter_mut().flatten() {
                edit_tree_range(range, &edit);
            }
            Arc::make_mut(&mut self.root).edit(&edit);
            record_edit(&mut self.edited, &edit);
            if let Some(running) = &mut self.background {
                running.pending.push(edit);
            }
        }
        if !edits.is_empty() {
            self.current = false;
            self.generation = next_generation();
        }
    }

    /// Reparse `text`, the current text, within `budget`. Returns whether the
    /// layers are now current; a running background parse defers reparsing
    /// to its rebase, and so does a state whose last attempt overran.
    pub fn parse_in_foreground(&mut self, text: &TextSnapshot, budget: Duration) -> bool {
        if self.current {
            return true;
        }
        if self.overran.is_some() || self.background.is_some() {
            return false;
        }
        // A parse that runs out of budget leaves its layers half updated, so
        // it works on a copy.
        let mut root = Arc::clone(&self.root);
        let mut parse = LayerParse {
            parser: &mut self.parser,
            text,
            resolver: &self.resolver,
            stop: Stop::At(Instant::now() + budget),
        };
        let window = self.window.as_deref().unwrap_or_default();
        if Arc::make_mut(&mut root)
            .parse(window, &self.edited, 0, &mut parse)
            .is_none()
        {
            self.overran = Some(budget);
            return false;
        }
        self.edited.clear();
        self.accept(root, true);
        true
    }

    /// Start parsing `text`, the current text, off the foreground.
    pub fn start_background_parse(&mut self, text: TextSnapshot) -> BackgroundParse {
        debug_assert!(self.background.is_none(), "one background parse at a time");
        let id = NEXT_PARSE.fetch_add(1, Ordering::Relaxed);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.background = Some(RunningParse {
            id,
            cancelled: Arc::clone(&cancelled),
            reparse: self.root.tree.is_some(),
            pending: Vec::new(),
        });
        BackgroundParse {
            id,
            root: Arc::clone(&self.root),
            window: self.window.clone().unwrap_or_default(),
            // From now on `edited` collects only the edits the result is
            // rebased over.
            edited: std::mem::take(&mut self.edited),
            resolver: Arc::clone(&self.resolver),
            text,
            cancelled,
        }
    }

    /// Accept a background result, rebased over the edits committed since its
    /// snapshot. Returns false, changing nothing, for a result this state did
    /// not start.
    pub fn finish_background_parse(&mut self, parsed: ParsedTree) -> bool {
        let Some(running) = self.background.take_if(|running| running.id == parsed.id) else {
            return false;
        };
        if self.overran.is_some_and(|budget| parsed.took <= budget) {
            self.overran = None;
        }
        let mut root = parsed.root;
        for edit in &running.pending {
            Arc::make_mut(&mut root).edit(edit);
        }
        self.accept(root, running.pending.is_empty());
        true
    }

    fn accept(&mut self, root: Arc<Layer>, current: bool) {
        self.replaced = Some(DiscardedLayers(std::mem::replace(&mut self.root, root)));
        self.current = current;
        self.generation = next_generation();
    }

    /// The layers the last accepted parse replaced, for the caller to drop off
    /// the foreground. Until taken they stay shared with the current trees,
    /// which makes the next edit copy what it touches.
    pub fn take_replaced_layers(&mut self) -> Option<DiscardedLayers> {
        self.replaced.take()
    }

    /// Sorted, non-overlapping highlights of `text`, the current text, within
    /// `range`.
    pub fn highlights(
        &self,
        text: &TextSnapshot,
        range: Range<usize>,
    ) -> Vec<(Range<usize>, Highlight)> {
        let mut spans = Vec::new();
        self.root
            .paint_highlights(text, &range, &mut QueryCursor::new(), &mut spans);
        spans
    }
}

impl Drop for SyntaxState {
    fn drop(&mut self) {
        if let Some(running) = &self.background {
            running.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

impl BackgroundParse {
    /// Parse to completion, or `None` once the state that started this parse
    /// has been dropped.
    pub fn run(self) -> Option<ParsedTree> {
        let Self {
            id,
            mut root,
            window,
            edited,
            resolver,
            text,
            cancelled,
        } = self;
        let started = Instant::now();
        let mut parser = Parser::new();
        let mut parse = LayerParse {
            parser: &mut parser,
            text: &text,
            resolver: &resolver,
            stop: Stop::When(&cancelled),
        };
        Arc::make_mut(&mut root).parse(&window, &edited, 0, &mut parse)?;
        Some(ParsedTree {
            id,
            root,
            took: started.elapsed(),
        })
    }
}

impl Layer {
    fn new(language: Arc<SyntaxLanguage>, host: Range<usize>) -> Self {
        Self {
            language,
            host,
            tree: None,
            injections: Vec::new(),
            edits: Vec::new(),
            base: 0,
            applied: 0,
        }
    }

    /// Whether this layer's parsed ranges contain `offset`. The host span
    /// holds them, and testing it first spares listing the ranges of every
    /// sibling.
    fn parses(&self, offset: usize) -> bool {
        self.host.start <= offset
            && offset < self.host.end
            && self.tree.as_ref().is_some_and(|tree| {
                tree.included_ranges()
                    .iter()
                    .any(|range| range.start_byte <= offset && offset < range.end_byte)
            })
    }

    /// Apply a committed edit to this layer's tree. Its injections apply it
    /// when they next catch up.
    fn edit(&mut self, edit: &InputEdit) {
        if let Some(tree) = &mut self.tree {
            tree.edit(edit);
        }
        if self.injections.is_empty() {
            return;
        }
        self.edits.push(*edit);
        if self.edits.len() > MAX_PENDING_EDITS {
            self.catch_up_injections();
        }
    }

    /// Apply the edits this injection is behind, `log`, of its parent, which
    /// has applied `end` in all. An edit before the injection leaves it as
    /// it is.
    fn catch_up(&mut self, log: &[InputEdit], end: usize) {
        for edit in log {
            if self.host.end >= edit.start_byte {
                self.host = edit_range(&self.host, edit);
                self.edit(edit);
            }
        }
        self.applied = end;
    }

    /// Bring every injection up to date, and drop the edits they applied.
    fn catch_up_injections(&mut self) {
        let end = self.base + self.edits.len();
        for injection in &mut self.injections {
            let behind = injection.applied < end;
            if behind || !injection.injections.is_empty() {
                let applied = injection.applied;
                let injection = Arc::make_mut(injection);
                if behind {
                    injection.catch_up(&self.edits[applied - self.base..], end);
                }
                injection.catch_up_injections();
            }
        }
        self.edits.clear();
        self.base = end;
    }

    /// The edits `injection` has yet to apply.
    fn behind(&self, injection: &Layer) -> &[InputEdit] {
        &self.edits[injection.applied - self.base..]
    }

    /// The span of `injection`'s host once the edits it is behind apply.
    fn host_of(&self, injection: &Layer) -> Range<usize> {
        let mut host = injection.host.clone();
        for edit in self.behind(injection) {
            if host.end >= edit.start_byte {
                host = edit_range(&host, edit);
            }
        }
        host
    }

    /// `injection` with the edits it is behind applied, shared when there
    /// are none.
    fn current(&self, injection: &Arc<Layer>) -> Arc<Layer> {
        let log = self.behind(injection);
        if log.is_empty() {
            return Arc::clone(injection);
        }
        let mut layer = Layer::clone(injection);
        layer.catch_up(log, self.base + self.edits.len());
        Arc::new(layer)
    }

    /// The first injection that parses `offset`, up to date.
    fn injection_at(&self, offset: usize) -> Option<Arc<Layer>> {
        self.injections.iter().find_map(|injection| {
            if !self.host_of(injection).contains(&offset) {
                return None;
            }
            let injection = self.current(injection);
            injection.parses(offset).then_some(injection)
        })
    }

    /// Reparse this layer over `ranges`, or the whole text when empty, then
    /// find its injections again where `edited` or the reparse changed it
    /// and parse those. `None` when the parse stops early, leaving the layer
    /// partly updated.
    fn parse(
        &mut self,
        ranges: &[TreeRange],
        edited: &[Range<usize>],
        depth: usize,
        parse: &mut LayerParse,
    ) -> Option<()> {
        let LayerParse {
            parser, text, stop, ..
        } = parse;
        self.catch_up_injections();
        parser
            .set_language(&self.language.grammar)
            .expect("compiled-in grammars match the tree-sitter ABI");
        if parser.set_included_ranges(ranges).is_err() {
            // Ranges from overlapping content nodes; leave the layer unparsed.
            return Some(());
        }
        let mut progress = |_: &_| {
            if stop.reached() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let Some(tree) = parser.parse_with_options(
            &mut |offset, _| text.chunk_at(offset),
            self.tree.as_ref(),
            Some(ParseOptions::new().progress_callback(&mut progress)),
        ) else {
            // A cancelled parse otherwise resumes on the next call.
            parser.reset();
            return None;
        };
        if nests_errors_too_deeply(&tree) {
            return Some(());
        }
        let old = self.tree.replace(tree);
        // Comparing trees costs as much as a small reparse, so only a layer
        // that can inject does it.
        if !self.language.can_inject() || depth == MAX_INJECTION_DEPTH {
            return Some(());
        }
        let changed = match old {
            Some(old) => old
                .changed_ranges(self.tree.as_ref()?)
                .map(|range| range.start_byte..range.end_byte)
                .chain(edited.iter().cloned())
                .collect(),
            None => std::iter::once(0..text.len()).collect(),
        };
        self.reinject(&merge(changed), depth, parse)
    }

    /// Replace the injections touching `changed` with those the injection
    /// query finds there now, and parse them.
    fn reinject(
        &mut self,
        changed: &[Range<usize>],
        depth: usize,
        parse: &mut LayerParse,
    ) -> Option<()> {
        let (mut stale, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.injections)
            .into_iter()
            .partition(|injection| changed.iter().any(|range| touches(&injection.host, range)));
        self.injections = kept;
        for found in self.find_injections(changed, parse.text, parse.resolver) {
            let same = |layer: &Layer| Arc::ptr_eq(&layer.language, &found.language);
            if self
                .injections
                .iter()
                .any(|layer| same(layer) && layer.host == found.host)
            {
                continue;
            }
            let mut layer = stale
                .iter()
                .position(|layer| same(layer) && touches(&layer.host, &found.host))
                .map(|index| Arc::unwrap_or_clone(stale.swap_remove(index)))
                .unwrap_or_else(|| Layer::new(Arc::clone(&found.language), 0..0));
            layer.host = found.host;
            layer.applied = self.base + self.edits.len();
            layer.parse(&found.ranges, changed, depth + 1, parse)?;
            self.injections.push(Arc::new(layer));
        }
        Some(())
    }

    /// The injections whose matched nodes touch `changed`, resolved and
    /// clipped to this layer's ranges.
    fn find_injections(
        &self,
        changed: &[Range<usize>],
        text: &TextSnapshot,
        resolver: &LanguageResolver,
    ) -> Vec<FoundInjection> {
        let language = &*self.language;
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let parent_ranges = tree.included_ranges();
        let mut cursor = QueryCursor::new();
        let mut found: Vec<FoundInjection> = Vec::new();
        for range in changed {
            cursor.set_byte_range(range.start.saturating_sub(1)..range.end.saturating_add(1));
            let node_text = |node: Node| {
                text.chunks(clamp(node.byte_range(), text))
                    .map(str::as_bytes)
            };
            let mut matches = cursor.matches(&language.injections, tree.root_node(), node_text);
            while let Some(found_match) = matches.next() {
                let pattern = &language.injection_patterns[found_match.pattern_index];
                let mut name = pattern.language.as_deref().map(str::to_owned);
                let mut content = Vec::new();
                let captures = found_match.captures();
                let host = captures
                    .iter()
                    .map(|capture| capture.node.start_byte())
                    .min()
                    .unwrap_or(0)
                    ..captures
                        .iter()
                        .map(|capture| capture.node.end_byte())
                        .max()
                        .unwrap_or(0);
                for capture in captures {
                    let node = capture.node;
                    if Some(capture.index) == language.injection_content {
                        content.push(node);
                    } else if Some(capture.index) == language.injection_language {
                        name = Some(text.read_range(clamp(node.byte_range(), text)));
                    }
                }
                let Some(injected) = name.and_then(|name| resolver(name.trim())) else {
                    continue;
                };
                let ranges = injection_ranges(&parent_ranges, &content, pattern.include_children);
                let duplicate = found
                    .iter()
                    .any(|other| other.host == host && Arc::ptr_eq(&other.language, &injected));
                if !ranges.is_empty() && !duplicate {
                    found.push(FoundInjection {
                        language: injected,
                        host,
                        ranges,
                    });
                }
            }
        }
        found
    }

    /// Paint this layer's highlights within `range`, then its injections'
    /// over them.
    fn paint_highlights(
        &self,
        text: &TextSnapshot,
        range: &Range<usize>,
        cursor: &mut QueryCursor,
        spans: &mut Vec<(Range<usize>, Highlight)>,
    ) {
        let Some(tree) = &self.tree else {
            return;
        };
        let language = &*self.language;
        let mut painted = Vec::new();
        for included in tree.included_ranges() {
            let clipped = included.start_byte.max(range.start)..included.end_byte.min(range.end);
            if clipped.is_empty() {
                continue;
            }
            cursor.set_byte_range(clipped.clone());
            let node_text = |node: Node| {
                text.chunks(clamp(node.byte_range(), text))
                    .map(str::as_bytes)
            };
            let mut captures = cursor.captures(&language.highlights, tree.root_node(), node_text);
            while let Some((found, index)) = captures.next() {
                let capture = found.captures()[*index];
                let Some(highlight) = language.capture_highlights[capture.index as usize] else {
                    continue;
                };
                let node = capture.node.byte_range();
                let node = node.start.max(clipped.start)..node.end.min(clipped.end);
                if !node.is_empty() {
                    let priority = language.pattern_priorities[found.pattern_index];
                    painted.push((priority, node, highlight));
                }
            }
        }
        // Stable, so equal priorities keep cursor order.
        painted.sort_by_key(|(priority, ..)| *priority);
        for (_, range, highlight) in painted {
            paint(spans, range, highlight);
        }
        for injection in &self.injections {
            let host = self.host_of(injection);
            if host.start < range.end && range.start < host.end {
                self.current(injection)
                    .paint_highlights(text, range, cursor, spans);
            }
        }
    }
}

/// The parts of the `content` nodes inside `parent`, the ranges of the layer
/// hosting them, without each node's named children unless
/// `include_children`, as nvim-treesitter injects them.
fn injection_ranges(
    parent: &[TreeRange],
    content: &[Node],
    include_children: bool,
) -> Vec<TreeRange> {
    let mut pieces = Vec::new();
    for node in content {
        let mut start = (node.start_byte(), node.start_position());
        if !include_children {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                pieces.push(tree_range(
                    start,
                    (child.start_byte(), child.start_position()),
                ));
                start = (child.end_byte(), child.end_position());
            }
        }
        pieces.push(tree_range(start, (node.end_byte(), node.end_position())));
    }
    let mut ranges: Vec<_> = pieces
        .iter()
        .flat_map(|piece| {
            parent.iter().filter_map(move |outer| {
                let start = if outer.start_byte > piece.start_byte {
                    (outer.start_byte, outer.start_point)
                } else {
                    (piece.start_byte, piece.start_point)
                };
                let end = if outer.end_byte < piece.end_byte {
                    (outer.end_byte, outer.end_point)
                } else {
                    (piece.end_byte, piece.end_point)
                };
                (start.0 < end.0).then(|| tree_range(start, end))
            })
        })
        .collect();
    ranges.sort_by_key(|range| range.start_byte);
    ranges
}

fn tree_range(start: (usize, Point), end: (usize, Point)) -> TreeRange {
    TreeRange {
        start_byte: start.0,
        end_byte: end.0,
        start_point: start.1,
        end_point: end.1,
    }
}

/// Whether `tree` nests nodes holding an error deeper than
/// [`MAX_ERROR_DEPTH`]. Walks only into nodes that hold one.
fn nests_errors_too_deeply(tree: &Tree) -> bool {
    if !tree.root_node().has_error() {
        return false;
    }
    let mut cursor = tree.walk();
    let mut depth = 0;
    loop {
        if cursor.node().has_error() && cursor.goto_first_child() {
            depth += 1;
            if depth > MAX_ERROR_DEPTH {
                return true;
            }
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
            depth -= 1;
        }
    }
}

/// The end tree-sitter gives a range that runs to the end of the text.
const TEXT_END: (usize, Point) = (
    u32::MAX as usize,
    Point {
        row: u32::MAX as usize,
        column: u32::MAX as usize,
    },
);

fn window_range(span: &WindowSpan) -> TreeRange {
    let point = |point: TextPoint| Point::new(point.line, point.column);
    let start = (span.start.0, point(span.start.1));
    let end = span
        .end
        .map_or(TEXT_END, |(offset, end)| (offset, point(end)));
    tree_range(start, end)
}

/// Move `range` with `edit` as tree-sitter moves a tree's included ranges,
/// so a window parses the same text before and after the edit.
fn edit_tree_range(range: &mut TreeRange, edit: &InputEdit) {
    let add = |a: Point, b: Point| {
        if b.row > 0 {
            Point::new(a.row + b.row, b.column)
        } else {
            Point::new(a.row, a.column + b.column)
        }
    };
    let sub = |a: Point, b: Point| {
        if a.row > b.row {
            Point::new(a.row - b.row, a.column)
        } else {
            Point::new(0, a.column.saturating_sub(b.column))
        }
    };
    if range.end_byte >= edit.old_end_byte {
        if range.end_byte != TEXT_END.0 {
            range.end_byte = edit.new_end_byte + (range.end_byte - edit.old_end_byte);
            range.end_point = add(
                edit.new_end_position,
                sub(range.end_point, edit.old_end_position),
            );
        }
    } else if range.end_byte > edit.start_byte {
        range.end_byte = edit.start_byte;
        range.end_point = edit.start_position;
    }
    if range.start_byte >= edit.old_end_byte {
        range.start_byte = edit.new_end_byte + (range.start_byte - edit.old_end_byte);
        range.start_point = add(
            edit.new_end_position,
            sub(range.start_point, edit.old_end_position),
        );
    } else if range.start_byte > edit.start_byte {
        range.start_byte = edit.start_byte;
        range.start_point = edit.start_position;
    }
}

/// `range` within the text, for nodes of a tree whose root spans past it.
fn clamp(range: Range<usize>, text: &TextSnapshot) -> Range<usize> {
    range.start.min(text.len())..range.end.min(text.len())
}

/// `range` after `edit`. A bound inside replaced text moves to the edge of
/// the replacement that keeps it covered.
fn edit_range(range: &Range<usize>, edit: &InputEdit) -> Range<usize> {
    let shift = |offset: usize, inside: usize| {
        if offset < edit.start_byte {
            offset
        } else if offset >= edit.old_end_byte {
            offset - edit.old_end_byte + edit.new_end_byte
        } else {
            inside
        }
    };
    shift(range.start, edit.start_byte)..shift(range.end, edit.new_end_byte)
}

/// Add `edit`'s replacement to `edited`, moving the earlier ranges with it.
fn record_edit(edited: &mut Vec<Range<usize>>, edit: &InputEdit) {
    for range in edited.iter_mut() {
        *range = edit_range(range, edit);
    }
    let range = edit.start_byte..edit.new_end_byte;
    match edited.last_mut() {
        // Typing extends one range rather than adding one per keystroke.
        Some(last) if touches(last, &range) => {
            *last = last.start.min(range.start)..last.end.max(range.end);
        }
        _ => edited.push(range),
    }
}

/// Sort `ranges` and merge those that overlap or touch.
fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// Whether two ranges overlap or share an endpoint.
fn touches(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// Paint `highlight` over `range`, replacing whatever `spans` had there.
fn paint(spans: &mut Vec<(Range<usize>, Highlight)>, range: Range<usize>, highlight: Highlight) {
    let first = spans.partition_point(|(span, _)| span.end <= range.start);
    let last = spans.partition_point(|(span, _)| span.start < range.end);
    let mut replacement = Vec::with_capacity(3);
    if first < last {
        let (head, head_highlight) = &spans[first];
        if head.start < range.start {
            replacement.push((head.start..range.start, *head_highlight));
        }
    }
    let tail = (first < last)
        .then(|| &spans[last - 1])
        .filter(|(tail, _)| tail.end > range.end)
        .map(|(tail, tail_highlight)| (range.end..tail.end, *tail_highlight));
    replacement.push((range, highlight));
    replacement.extend(tail);
    spans.splice(first..last, replacement);
}

fn input_edit(edit: &BufferEdit) -> InputEdit {
    let point = |point: TextPoint| Point::new(point.line, point.column);
    match edit {
        BufferEdit::Insert {
            at,
            inserted_len,
            at_point,
            end_point,
            ..
        } => InputEdit {
            start_byte: *at,
            old_end_byte: *at,
            new_end_byte: at + inserted_len,
            start_position: point(*at_point),
            old_end_position: point(*at_point),
            new_end_position: point(*end_point),
        },
        BufferEdit::Delete {
            range,
            start_point,
            end_point,
            ..
        } => InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: range.start,
            start_position: point(*start_point),
            old_end_position: point(*end_point),
            new_end_position: point(*start_point),
        },
    }
}

#[cfg(test)]
mod tests;
