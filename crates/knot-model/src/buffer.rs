//! The text model of a document: text, history, anchored geometry,
//! extension contributions, and language and syntax state.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use knot_core::{
    anchored_range::{AnchoredRangeId, AnchoredRangeStore},
    buffer::{BufferEdit, TextBuffer},
};
use knot_protocol::{BufferHandle, BufferSubscriptionId, ExtensionKey};
use knot_protocol::{
    ByteRange, ContributionChange, ContributionCommand, Decoration, EditorContribution,
    ExtensionId, ExtensionLifecycleId, GutterMark, SnapshotText, VirtualText,
};

use crate::{
    editing::{EditingConfiguration, SyntaxFamily},
    history::{EditGrouping, EditHistory, HistoryViewChange, HistoryViewState},
    indentation,
    syntax::{
        BackgroundParse, DiscardedLayers, FOREGROUND_BUDGET, ParsedTree, SyntaxLanguage,
        SyntaxState,
        brackets::BracketPair,
        indent::{LineIndent, LineSource},
    },
    theme::{Highlight, color},
};

/// The extension lifecycle whose complete contribution set is stored in this buffer.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ContributionSource {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
}

#[cfg(any(test, feature = "test-support"))]
impl ContributionSource {
    pub fn fixture() -> Self {
        Self {
            extension: ExtensionId::new(1),
            lifecycle: ExtensionLifecycleId::new(1),
        }
    }
}

/// Where a decoration naming color `key` paints among overlapping ones:
/// status colors above every other key, the most severe on top.
pub fn decoration_precedence(key: &str) -> u8 {
    match key {
        color::INFO => 1,
        color::WARNING => 2,
        color::ERROR => 3,
        _ => 0,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedEditorContribution {
    pub range: ByteRange,
    pub source: ContributionSource,
    pub decoration: Option<Decoration>,
    pub gutter: Option<GutterMark>,
    pub command: Option<ContributionCommand>,
    pub change: Option<ContributionChange>,
    pub virtual_text: Option<VirtualText>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContributionError {
    Closed,
    InvalidRange,
    RevisionConflict,
    NotFound,
}

/// A lifecycle-owned position that follows edits.
struct Mark {
    source: ContributionSource,
    /// A zero-width anchored range; the mark is its start.
    range: AnchoredRangeId,
}

/// Whether foreground-owned text mutations are permitted for a buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufferAccessPolicy {
    Editable,
    ReadOnly,
}

struct ContributionSet {
    anchored_ranges: Vec<AnchoredRangeId>,
}

#[derive(Clone)]
struct ContributionMetadata {
    source: ContributionSource,
    decoration: Option<Decoration>,
    gutter: Option<GutterMark>,
    command: Option<ContributionCommand>,
    change: Option<ContributionChange>,
    virtual_text: Option<VirtualText>,
}

struct ContributionRegistry {
    sets: HashMap<ContributionSource, ContributionSet>,
    metadata: HashMap<AnchoredRangeId, ContributionMetadata>,
}

impl ContributionRegistry {
    fn new() -> Self {
        Self {
            sets: HashMap::new(),
            metadata: HashMap::new(),
        }
    }
}

/// The authoritative text of a document, owned by the foreground.
///
/// Commits keep the syntax tree current within a foreground budget; a tree
/// left behind continues through [`BufferModel::start_syntax_parse`], whose
/// job the owner runs off the foreground and returns to
/// [`BufferModel::finish_syntax_parse`].
pub struct BufferModel {
    buffer: TextBuffer,
    access_policy: BufferAccessPolicy,
    anchored_ranges: AnchoredRangeStore,
    contributions: ContributionRegistry,
    marks: HashMap<u64, Mark>,
    next_mark: u64,
    revision: u64,
    content_state: u64,
    next_content_state: u64,
    revision_content_states: Vec<u64>,
    open: bool,
    pending_changes: VecDeque<CommittedBufferChange>,
    /// The lines each recent revision changed, for views that lay lines out
    /// incrementally; the oldest entries drop first.
    line_changes: VecDeque<(u64, LineChange)>,
    /// The lines the commit in progress changed, recorded under its
    /// revision once that is assigned.
    committing_lines: Option<LineChange>,
    snapshot_cache: RefCell<Option<CachedSnapshot>>,
    history: EditHistory,
    history_replay_generation: u64,
    history_view_restore: Option<HistoryViewRestore>,
    /// The language ID, which may name no registered language.
    language: Option<String>,
    /// Whether `language` was chosen rather than detected.
    language_explicit: bool,
    /// The identity of the document presenting this buffer, which scopes
    /// its settings. Absent for buffers no document owns.
    document: Option<uuid::Uuid>,
    /// Derived syntax tree, kept current with every commit.
    syntax: Option<SyntaxState>,
    /// How long a commit may reparse on the foreground.
    syntax_budget: Duration,
    /// The byte range each editor last laid out, by editor key; a large
    /// buffer parses only around them.
    visible_ranges: Vec<(u64, Range<usize>)>,
    /// The fold regions of the current text and syntax.
    fold_regions: RefCell<Option<folds::FoldRegions>>,
    /// The document symbols of the current text and syntax.
    document_symbols: RefCell<Option<symbols::CachedSymbols>>,
    /// The text objects of the current text and syntax.
    text_objects: RefCell<Option<textobjects::CachedTextObjects>>,
    /// Whole-document reads, so tests can assert that views never make them.
    #[cfg(any(test, feature = "test-support"))]
    whole_text_reads: std::cell::Cell<usize>,
    /// Syntax highlight queries, so tests can assert that views share them.
    #[cfg(any(test, feature = "test-support"))]
    syntax_queries: std::cell::Cell<usize>,
}

/// A line's 0-based number, byte start, and text without its terminator.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LineText {
    pub line: usize,
    pub start: usize,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryViewRestore {
    pub generation: u64,
    revision: u64,
    pub state: HistoryViewState,
}

#[derive(Clone)]
struct CachedSnapshot {
    revision: u64,
    range: ByteRange,
    text: Arc<[u16]>,
}

/// How many recent revisions [`BufferModel::line_changes_since`] covers.
const LINE_CHANGE_HISTORY: usize = 64;

/// Lines one or more commits replaced: lines `first..old_end` before them
/// are lines `first..new_end` after them. It may cover unchanged lines.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineChange {
    pub first: usize,
    pub old_end: usize,
    pub new_end: usize,
    /// For a change within line `first` alone, the bytes of it that changed.
    pub columns: Option<ColumnChange>,
}

/// The bytes one line's change replaced: bytes `start..old_end` of the line
/// before are bytes `start..new_end` after.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ColumnChange {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
}

impl ColumnChange {
    /// One change covering this one followed by `next` on the same line.
    fn then(self, next: Self) -> Self {
        // The end of both, in the line between them; past each change's
        // end, its text moved only by its length.
        let end = self.new_end.max(next.old_end);
        Self {
            start: self.start.min(next.start),
            old_end: end - self.new_end + self.old_end,
            new_end: end + next.new_end - next.old_end,
        }
    }
}

impl LineChange {
    fn of_edit(edit: &BufferEdit) -> Self {
        match edit {
            BufferEdit::Insert {
                at_point,
                end_point,
                ..
            } => Self {
                first: at_point.line,
                old_end: at_point.line + 1,
                new_end: end_point.line + 1,
                columns: (end_point.line == at_point.line).then_some(ColumnChange {
                    start: at_point.column,
                    old_end: at_point.column,
                    new_end: end_point.column,
                }),
            },
            BufferEdit::Delete {
                start_point,
                end_point,
                ..
            } => Self {
                first: start_point.line,
                old_end: end_point.line + 1,
                new_end: start_point.line + 1,
                columns: (end_point.line == start_point.line).then_some(ColumnChange {
                    start: start_point.column,
                    old_end: end_point.column,
                    new_end: start_point.column,
                }),
            },
        }
    }

    /// One change covering this one followed by `next`, whose lines are
    /// numbered after this one.
    pub fn then(self, next: Self) -> Self {
        let shift = |line: usize, by: isize| line.saturating_add_signed(by);
        let delta = self.new_end as isize - self.old_end as isize;
        let next_delta = next.new_end as isize - next.old_end as isize;
        let next_old_end = if next.old_end <= self.first {
            next.old_end
        } else if next.old_end >= self.new_end {
            shift(next.old_end, -delta)
        } else {
            self.old_end
        };
        let new_end = if self.new_end <= next.first {
            self.new_end
        } else if self.new_end >= next.old_end {
            shift(self.new_end, next_delta)
        } else {
            next.new_end
        };
        let columns = match (self.columns, next.columns) {
            (Some(columns), Some(next_columns)) if self.first == next.first => {
                Some(columns.then(next_columns))
            }
            _ => None,
        };
        Self {
            first: self.first.min(next.first),
            old_end: self.old_end.max(next_old_end),
            new_end: new_end.max(next.new_end),
            columns,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommittedBufferChange {
    pub before_revision: u64,
    pub revision: u64,
    pub edits: Vec<knot_protocol::TextEdit>,
}

impl BufferModel {
    pub fn from_text(text: impl Into<Arc<str>>) -> Self {
        Self::with_access_policy(text, BufferAccessPolicy::Editable)
    }

    pub fn from_read_only_text(text: impl Into<Arc<str>>) -> Self {
        Self::with_access_policy(text, BufferAccessPolicy::ReadOnly)
    }

    /// A model whose revision 0 holds `baseline` and whose current content is
    /// `text`, committed as one edit with an empty undo history. Dirty state
    /// then derives from comparing against the baseline revision, so text equal
    /// to its baseline is clean.
    pub fn from_recovered_text(baseline: impl Into<Arc<str>>, text: &str) -> Self {
        let mut model = Self::from_text(baseline);
        if model.text() != text {
            let len = model.buffer.len();
            model.commit_replacement(0..len, text, None, None);
        }
        model.history = EditHistory::default();
        model.pending_changes.clear();
        model
    }

    fn with_access_policy(text: impl Into<Arc<str>>, access_policy: BufferAccessPolicy) -> Self {
        Self {
            buffer: TextBuffer::from_text(text),
            access_policy,
            anchored_ranges: AnchoredRangeStore::new(),
            contributions: ContributionRegistry::new(),
            marks: HashMap::new(),
            next_mark: 1,
            revision: 0,
            content_state: 0,
            next_content_state: 1,
            revision_content_states: vec![0],
            open: true,
            pending_changes: VecDeque::new(),
            line_changes: VecDeque::new(),
            committing_lines: None,
            snapshot_cache: RefCell::new(None),
            history: EditHistory::default(),
            history_replay_generation: 0,
            history_view_restore: None,
            language: None,
            language_explicit: false,
            document: None,
            syntax: None,
            syntax_budget: FOREGROUND_BUDGET,
            visible_ranges: Vec::new(),
            fold_regions: RefCell::new(None),
            document_symbols: RefCell::new(None),
            text_objects: RefCell::new(None),
            #[cfg(any(test, feature = "test-support"))]
            whole_text_reads: Default::default(),
            #[cfg(any(test, feature = "test-support"))]
            syntax_queries: Default::default(),
        }
    }

    pub fn text(&self) -> String {
        self.read(0..self.buffer.len())
    }

    /// Text in a byte range on character boundaries.
    pub fn read(&self, range: Range<usize>) -> String {
        #[cfg(any(test, feature = "test-support"))]
        if range.start == 0 && range.end == self.buffer.len() && !range.is_empty() {
            self.whole_text_reads.set(self.whole_text_reads.get() + 1);
        }
        self.buffer.read_range(range)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn whole_text_reads(&self) -> usize {
        self.whole_text_reads.get()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn syntax_queries(&self) -> usize {
        self.syntax_queries.get()
    }

    /// The syntax state, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn syntax_for_test(&self) -> Option<&SyntaxState> {
        self.syntax.as_ref()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_syntax_budget(&mut self, budget: Duration) {
        self.syntax_budget = budget;
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.len() == 0
    }

    pub fn is_char_boundary(&self, offset: usize) -> bool {
        self.buffer.is_char_boundary(offset)
    }

    /// Number of lines; always at least one.
    pub fn line_count(&self) -> usize {
        self.buffer.line_count()
    }

    /// Byte range of `line`, excluding its `\n` terminator but including any
    /// preceding `\r`.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.buffer.line_start(line);
        let end = if line + 1 < self.buffer.line_count() {
            self.buffer.line_start(line + 1) - 1
        } else {
            self.buffer.len()
        };
        start..end
    }

    /// The terminator inserted newlines should use: `\r\n` when the first
    /// line ends with one, otherwise `\n`.
    pub fn line_ending(&self) -> &'static str {
        if self.buffer.line_count() < 2 {
            return "\n";
        }
        let end = self.line_range(0).end;
        if end > 0 && self.is_char_boundary(end - 1) && self.read(end - 1..end) == "\r" {
            "\r\n"
        } else {
            "\n"
        }
    }

    pub fn line_of_offset(&self, offset: usize) -> usize {
        self.buffer.line_of_offset(offset)
    }

    /// The range of a 0-based line without its `\n` or `\r\n` terminator, or
    /// `None` past the last line.
    pub fn line_content_range(&self, line: u64) -> Option<Range<usize>> {
        let line = usize::try_from(line)
            .ok()
            .filter(|line| *line < self.line_count())?;
        let mut range = self.line_range(line);
        if line + 1 < self.line_count()
            && range.end > range.start
            && self.is_char_boundary(range.end - 1)
            && self.read(range.end - 1..range.end) == "\r"
        {
            range.end -= 1;
        }
        Some(range)
    }

    /// The lines `first..=last` (0-based), each with its text without the
    /// terminator and its byte start, or `None` unless `first <= last` and
    /// `last` is a line of the buffer.
    pub fn lines_between(&self, first: u64, last: u64) -> Option<Vec<LineText>> {
        if first > last {
            return None;
        }
        let ranges = (first..=last)
            .map(|line| self.line_content_range(line))
            .collect::<Option<Vec<_>>>()?;
        Some(
            ranges
                .into_iter()
                .zip(first..)
                .map(|(range, line)| LineText {
                    line: line as usize,
                    start: range.start,
                    text: self.read(range),
                })
                .collect(),
        )
    }

    /// The line holding `offset`, a valid position, and the lines up to
    /// `radius` on each side of it, clamped to the buffer.
    pub fn lines_around(&self, offset: usize, radius: usize) -> (usize, Vec<LineText>) {
        let line = self.line_of_offset(offset);
        let first = line.saturating_sub(radius);
        let last = (line + radius).min(self.line_count() - 1);
        let lines = self
            .lines_between(first as u64, last as u64)
            .unwrap_or_default();
        (line, lines)
    }

    /// A byte offset an extension named, or `None` unless it is on a
    /// character boundary within the text.
    pub fn text_offset(&self, offset: u64) -> Option<usize> {
        usize::try_from(offset)
            .ok()
            .filter(|offset| *offset <= self.len() && self.is_char_boundary(*offset))
    }

    /// The 0-based line holding a byte offset; see [`Self::text_offset`].
    pub fn line_at_offset(&self, offset: u64) -> Option<usize> {
        self.text_offset(offset)
            .map(|offset| self.line_of_offset(offset))
    }

    /// Document-wide UTF-16 offset of a byte offset on a character boundary.
    pub fn utf16_of_offset(&self, offset: usize) -> usize {
        self.buffer.utf16_of_offset(offset)
    }

    /// Byte offset of a document-wide UTF-16 offset. Offsets inside a
    /// surrogate pair round up; offsets past the end clamp.
    pub fn offset_of_utf16(&self, utf16: usize) -> usize {
        self.buffer.offset_of_utf16(utf16)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The lines every commit after `revision` changed, as one change; `None`
    /// when `revision` is current or older than the retained history.
    pub fn line_changes_since(&self, revision: u64) -> Option<LineChange> {
        let first = self
            .line_changes
            .partition_point(|(changed, _)| *changed <= revision);
        let mut changes = self.line_changes.range(first..);
        let (next, change) = changes.next()?;
        (*next == revision + 1)
            .then(|| changes.fold(*change, |covered, (_, change)| covered.then(*change)))
    }

    pub fn content_matches_revision(&self, revision: u64) -> bool {
        usize::try_from(revision)
            .ok()
            .and_then(|revision| self.revision_content_states.get(revision))
            .is_some_and(|state| *state == self.content_state)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn is_editable(&self) -> bool {
        self.open && self.access_policy == BufferAccessPolicy::Editable
    }

    /// Atomically replace one source-owned set against the current revision.
    pub fn replace_contributions(
        &mut self,
        source: ContributionSource,
        contributions: &[EditorContribution],
        if_revision: u64,
    ) -> Result<(), ContributionError> {
        let ranges = self.check_contribution_ranges(
            contributions.iter().map(|contribution| contribution.range),
            if_revision,
        )?;
        let validated = ranges
            .into_iter()
            .zip(contributions)
            .map(|(range, contribution)| {
                (
                    range,
                    contribution.decoration.clone(),
                    contribution.gutter.clone(),
                    contribution.command.clone(),
                    contribution.change,
                    contribution.virtual_text.clone(),
                )
            });

        if let Some(previous) = self.contributions.sets.remove(&source) {
            for id in previous.anchored_ranges {
                self.anchored_ranges.remove(id);
                self.contributions.metadata.remove(&id);
            }
        }

        let mut anchored_range_ids = Vec::with_capacity(contributions.len());
        for (range, decoration, gutter, command, change, virtual_text) in validated {
            let id = self
                .anchored_ranges
                .add(&self.buffer, range.start, range.end);
            self.contributions.metadata.insert(
                id,
                ContributionMetadata {
                    source,
                    decoration,
                    gutter,
                    command,
                    change,
                    virtual_text,
                },
            );
            anchored_range_ids.push(id);
        }
        self.contributions.sets.insert(
            source,
            ContributionSet {
                anchored_ranges: anchored_range_ids,
            },
        );
        Ok(())
    }

    /// Check a contribution set's ranges against the current revision: each
    /// must lie on character boundaries within the text, and a nonempty set
    /// needs a nonempty buffer.
    pub fn check_contribution_ranges(
        &self,
        ranges: impl IntoIterator<Item = ByteRange>,
        if_revision: u64,
    ) -> Result<Vec<Range<usize>>, ContributionError> {
        if !self.open {
            return Err(ContributionError::Closed);
        }
        if if_revision != self.revision {
            return Err(ContributionError::RevisionConflict);
        }
        ranges
            .into_iter()
            .map(|range| {
                let range = self.checked_range(range).map_err(|error| match error {
                    BufferAccessError::Closed => ContributionError::Closed,
                    _ => ContributionError::InvalidRange,
                })?;
                if self.buffer.is_empty() {
                    return Err(ContributionError::InvalidRange);
                }
                Ok(range)
            })
            .collect()
    }

    /// Create a mark at `offset` for `source`. It stays with the character
    /// after it across edits, so text inserted at it moves it, and is gone
    /// once a deletion removes the text it sat in. An empty buffer has no text
    /// to mark.
    pub fn create_mark(
        &mut self,
        source: ContributionSource,
        offset: usize,
    ) -> Result<u64, ContributionError> {
        let range = self
            .checked_range(ByteRange {
                start_byte_offset: offset,
                end_byte_offset: offset,
            })
            .map_err(|error| match error {
                BufferAccessError::Closed => ContributionError::Closed,
                _ => ContributionError::InvalidRange,
            })?;
        if self.buffer.is_empty() {
            return Err(ContributionError::InvalidRange);
        }
        let range = self
            .anchored_ranges
            .add(&self.buffer, range.start, range.end);
        let id = self.next_mark;
        self.next_mark += 1;
        self.marks.insert(id, Mark { source, range });
        Ok(id)
    }

    /// The offset of `source`'s mark `id`, or `None` once it was disposed or
    /// its text was deleted.
    pub fn mark_position(&self, source: ContributionSource, id: u64) -> Option<usize> {
        let mark = self.marks.get(&id).filter(|mark| mark.source == source)?;
        self.anchored_ranges
            .resolve(&self.buffer, mark.range)
            .map(|range| range.start)
    }

    /// Remove `source`'s mark `id`; a mark already gone is not an error.
    pub fn dispose_mark(&mut self, source: ContributionSource, id: u64) {
        if self
            .marks
            .get(&id)
            .is_some_and(|mark| mark.source == source)
            && let Some(mark) = self.marks.remove(&id)
        {
            self.anchored_ranges.remove(mark.range);
        }
    }

    pub fn dispose_contributions(
        &mut self,
        source: ContributionSource,
    ) -> Result<(), ContributionError> {
        if !self.open {
            return Err(ContributionError::Closed);
        }
        if !self.contributions.sets.contains_key(&source) {
            return Err(ContributionError::NotFound);
        }
        self.remove_contribution_set(source);
        Ok(())
    }

    /// Remove everything one lifecycle owns in this buffer; true when
    /// contributions were removed, which are the only part painted.
    pub fn remove_lifecycle_state(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> bool {
        let owner = ContributionSource {
            extension,
            lifecycle,
        };
        let owned = self
            .marks
            .iter()
            .filter(|(_, mark)| mark.source == owner)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in owned {
            self.dispose_mark(owner, id);
        }
        let sources: Vec<_> = self
            .contributions
            .sets
            .keys()
            .copied()
            .filter(|source| {
                *source
                    == ContributionSource {
                        extension,
                        lifecycle,
                    }
            })
            .collect();
        let changed = !sources.is_empty();
        for source in sources {
            self.remove_contribution_set(source);
        }
        changed
    }

    fn remove_contribution_set(&mut self, source: ContributionSource) {
        let Some(set) = self.contributions.sets.remove(&source) else {
            return;
        };
        for id in set.anchored_ranges {
            self.anchored_ranges.remove(id);
            self.contributions.metadata.remove(&id);
        }
    }

    /// Feed a commit's primitive edits to every edit-log observer, then
    /// discard them.
    fn observe_committed_edits(&mut self, seq: usize) {
        self.committing_lines = self
            .buffer
            .edits_since(seq)
            .iter()
            .map(LineChange::of_edit)
            .reduce(LineChange::then);
        if let Some(syntax) = &mut self.syntax {
            syntax.edit(self.buffer.edits_since(seq));
        }
        self.update_syntax_window();
        if let Some(syntax) = self.syntax.as_mut().filter(|syntax| syntax.needs_parse()) {
            syntax.parse_in_foreground(&self.buffer.snapshot(), self.syntax_budget);
        }
        let consumed = self.anchored_ranges.stabilize(&self.buffer).consumed;
        self.buffer.discard_edits_before(self.buffer.edit_seq());
        if consumed.is_empty() {
            return;
        }

        let consumed = consumed.into_iter().collect::<HashSet<_>>();
        self.marks.retain(|_, mark| !consumed.contains(&mark.range));
        self.contributions
            .metadata
            .retain(|id, _| !consumed.contains(id));
        for set in self.contributions.sets.values_mut() {
            set.anchored_ranges.retain(|id| !consumed.contains(id));
        }
    }

    pub fn resolved_contributions(&self) -> Vec<ResolvedEditorContribution> {
        let mut resolved = self
            .contributions
            .metadata
            .iter()
            .filter_map(|(&id, metadata)| {
                self.anchored_ranges
                    .resolve(&self.buffer, id)
                    .map(|range| (metadata, id, range))
            })
            .collect::<Vec<_>>();
        resolved.sort_unstable_by_key(|(metadata, id, _)| {
            (
                metadata
                    .decoration
                    .as_ref()
                    .map_or(0, |decoration| decoration_precedence(&decoration.color)),
                *id,
            )
        });
        resolved
            .into_iter()
            .map(|(metadata, _, range)| ResolvedEditorContribution {
                range: ByteRange {
                    start_byte_offset: range.start,
                    end_byte_offset: range.end,
                },
                source: metadata.source,
                decoration: metadata.decoration.clone(),
                gutter: metadata.gutter.clone(),
                command: metadata.command.clone(),
                change: metadata.change,
                virtual_text: metadata.virtual_text.clone(),
            })
            .collect()
    }

    /// The lines covered by `added` or `modified` change contributions,
    /// merged into ascending, non-overlapping ranges. A range ending at a line
    /// start does not cover that line.
    pub fn changed_lines(&self) -> Vec<Range<usize>> {
        let mut lines = self
            .contributions
            .metadata
            .iter()
            .filter(|(_, metadata)| {
                matches!(
                    metadata.change,
                    Some(ContributionChange::Added | ContributionChange::Modified)
                )
            })
            .filter_map(|(&id, _)| self.anchored_ranges.resolve(&self.buffer, id))
            .map(|range| {
                let first = self.line_of_offset(range.start);
                let last = self.line_of_offset(range.end.max(range.start + 1) - 1);
                first..last.max(first) + 1
            })
            .collect::<Vec<_>>();
        lines.sort_unstable_by_key(|range| range.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for range in lines {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
        }
        merged
    }

    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn language_is_explicit(&self) -> bool {
        self.language_explicit
    }

    /// Record the buffer's language ID. Syntax follows separately, since
    /// resolving the ID needs the application's language registry.
    pub fn set_language(&mut self, language: Option<String>, explicit: bool) {
        self.language = language;
        self.language_explicit = explicit;
    }

    /// The identity of the document presenting this buffer.
    pub fn document(&self) -> Option<uuid::Uuid> {
        self.document
    }

    pub fn set_document(&mut self, document: uuid::Uuid) {
        self.document = Some(document);
    }

    /// The indentation style and width the leading lines of the text use, if
    /// clear.
    pub fn detect_indentation(&self) -> indentation::DetectedIndentation {
        let lines = self.line_count().min(indentation::DETECTION_LINES);
        let text = self.buffer.read_range(0..self.line_range(lines - 1).end);
        indentation::detect(text.lines())
    }

    /// The editing data of the language at `offset`: the deepest syntax
    /// layer's, so a code fence uses its own language's comment tokens.
    pub fn editing_at(&self, offset: usize) -> Option<Arc<EditingConfiguration>> {
        self.syntax
            .as_ref()
            .map(|syntax| Arc::clone(syntax.language_at(offset).editing()))
    }

    /// The ID of the language at `offset`: the deepest syntax layer's, so a
    /// code fence reports its own language. `None` without a syntax state.
    pub fn language_id_at(&self, offset: usize) -> Option<String> {
        self.syntax
            .as_ref()
            .map(|syntax| syntax.language_at(offset).id().to_owned())
    }

    /// The bracket touching `offset`, the one ending there first, and its
    /// partner. `None` without a syntax state.
    pub fn bracket_at(&self, offset: usize) -> Option<(Range<usize>, Range<usize>)> {
        self.syntax
            .as_ref()?
            .bracket_at(&self.buffer.snapshot(), offset)
    }

    /// The string or comment a caret at `offset` is inside, if any.
    pub fn syntax_family_at(&self, offset: usize) -> Option<SyntaxFamily> {
        self.syntax
            .as_ref()?
            .family_at(&self.buffer.snapshot(), offset)
    }

    /// The innermost bracket pair around `offset`.
    pub fn enclosing_brackets(&self, offset: usize) -> Option<BracketPair> {
        self.syntax
            .as_ref()?
            .enclosing_brackets(&self.buffer.snapshot(), offset)
    }

    /// The smallest syntax node larger than `range` that holds it, in any
    /// layer.
    pub fn expanded_selection(&self, range: Range<usize>) -> Option<Range<usize>> {
        self.syntax.as_ref()?.expanded_selection(range)
    }

    /// The rows of `rows` whose indentation the language's indent query
    /// changes, with their new columns at `indent` columns per level and
    /// `tab` per tab stop. Empty without a syntax state.
    pub fn reindent(&self, rows: Range<usize>, indent: usize, tab: usize) -> Vec<(usize, usize)> {
        self.syntax.as_ref().map_or_else(Vec::new, |syntax| {
            syntax.reindent(&self.buffer.snapshot(), self, rows, indent, tab)
        })
    }

    /// The language the current syntax state parses, if any.
    pub fn syntax_language(&self) -> Option<&Arc<SyntaxLanguage>> {
        self.syntax.as_ref().map(SyntaxState::language)
    }

    /// Parse this buffer with a fresh `syntax`, discarding any previous
    /// tree and its running parse, or stop parsing with `None`.
    pub fn set_syntax(&mut self, syntax: Option<SyntaxState>) {
        self.syntax = syntax;
        self.update_syntax_window();
        if let Some(syntax) = &mut self.syntax {
            syntax.parse_in_foreground(&self.buffer.snapshot(), self.syntax_budget);
        }
    }

    /// A parse of the current text to run off the foreground, when the tree
    /// lags the text and no parse is running.
    pub fn start_syntax_parse(&mut self) -> Option<BackgroundParse> {
        self.update_syntax_window();
        let syntax = self.syntax.as_mut().filter(|syntax| syntax.needs_parse())?;
        Some(syntax.start_background_parse(self.buffer.snapshot()))
    }

    /// Accept the result of a parse from [`Self::start_syntax_parse`],
    /// rebased over the commits made since, and reparse what remains within
    /// the foreground budget. Returns false, changing nothing, for a result
    /// of a syntax state this buffer no longer has.
    pub fn finish_syntax_parse(&mut self, parsed: ParsedTree) -> bool {
        let Some(syntax) = &mut self.syntax else {
            return false;
        };
        if !syntax.finish_background_parse(parsed) {
            return false;
        }
        if syntax.needs_parse() {
            syntax.parse_in_foreground(&self.buffer.snapshot(), self.syntax_budget);
        }
        true
    }

    /// The layers the last accepted parse replaced, to drop off the
    /// foreground.
    pub fn take_replaced_syntax_layers(&mut self) -> Option<DiscardedLayers> {
        self.syntax.as_mut()?.take_replaced_layers()
    }

    /// Identifies the current syntax highlights; `None` without syntax.
    pub fn syntax_generation(&self) -> Option<u64> {
        self.syntax.as_ref().map(SyntaxState::generation)
    }

    /// Sorted, non-overlapping syntax highlights within `range`.
    pub fn syntax_highlights(&self, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
        #[cfg(any(test, feature = "test-support"))]
        self.syntax_queries.set(self.syntax_queries.get() + 1);
        self.syntax.as_ref().map_or_else(Vec::new, |syntax| {
            syntax.highlights(&self.buffer.snapshot(), range)
        })
    }

    pub fn add_view_position(&mut self, range: Range<usize>) -> Option<AnchoredRangeId> {
        if self.buffer.is_empty() {
            return None;
        }
        Some(
            self.anchored_ranges
                .add_persistent(&self.buffer, range.start, range.end),
        )
    }

    /// How many anchored ranges the buffer tracks, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn anchored_range_count(&self) -> usize {
        self.anchored_ranges.len()
    }

    /// Anchor a range a view paints, which a deletion consuming its text
    /// removes, as it removes a contribution; resolve and remove it as a view
    /// position. The range must lie within the text.
    pub fn add_view_range(&mut self, range: Range<usize>) -> AnchoredRangeId {
        self.anchored_ranges
            .add(&self.buffer, range.start, range.end)
    }

    pub fn replace_view_position(
        &mut self,
        id: Option<AnchoredRangeId>,
        range: Range<usize>,
    ) -> Option<AnchoredRangeId> {
        if self.buffer.is_empty() {
            return id;
        }
        if let Some(id) = id {
            self.anchored_ranges.remove(id);
        }
        self.add_view_position(range)
    }

    pub fn resolve_view_position(&self, id: Option<AnchoredRangeId>) -> Option<Range<usize>> {
        self.anchored_ranges.resolve(&self.buffer, id?)
    }

    pub fn remove_view_position(&mut self, id: Option<AnchoredRangeId>) {
        if let Some(id) = id {
            self.anchored_ranges.remove(id);
        }
    }

    /// Validate a public UTF-8 byte range before it reaches `TextBuffer`.
    ///
    /// Core buffer operations deliberately assert their preconditions. The
    /// foreground editor host converts externally supplied offsets into this
    /// recoverable result instead.
    pub fn checked_range(&self, range: ByteRange) -> Result<Range<usize>, BufferAccessError> {
        if !self.open {
            return Err(BufferAccessError::Closed);
        }

        let range = range.start_byte_offset..range.end_byte_offset;
        if range.start > range.end
            || range.end > self.buffer.len()
            || !self.buffer.is_char_boundary(range.start)
            || !self.buffer.is_char_boundary(range.end)
        {
            return Err(BufferAccessError::InvalidRange);
        }
        Ok(range)
    }

    /// Read a host-validated UTF-8 byte range without exposing core's
    /// assertion-based API to the extension boundary.
    pub fn read_checked(&self, range: ByteRange) -> Result<String, BufferAccessError> {
        let range = self.checked_range(range)?;
        Ok(self.buffer.read_range(range))
    }

    pub fn snapshot(
        &self,
        range: Option<ByteRange>,
    ) -> Result<knot_protocol::TextSnapshot, BufferAccessError> {
        let range = range.unwrap_or(ByteRange {
            start_byte_offset: 0,
            end_byte_offset: self.buffer.len(),
        });
        if let Some(cached) = self.snapshot_cache.borrow().as_ref()
            && cached.revision == self.revision
            && cached.range == range
        {
            return Ok(knot_protocol::TextSnapshot {
                text: SnapshotText(Arc::clone(&cached.text)),
                range,
                revision: self.revision,
            });
        }

        let text = SnapshotText::from_utf8(&self.read_checked(range)?).0;
        *self.snapshot_cache.borrow_mut() = Some(CachedSnapshot {
            revision: self.revision,
            range,
            text: Arc::clone(&text),
        });
        Ok(knot_protocol::TextSnapshot {
            text: SnapshotText(text),
            range,
            revision: self.revision,
        })
    }

    /// Validate and atomically apply an extension edit batch.
    ///
    /// Ranges remain in the pre-commit coordinate space because mutations run
    /// from the final range backwards.
    pub fn apply_edits(
        &mut self,
        edits: &[knot_protocol::TextEdit],
        if_revision: u64,
    ) -> Result<bool, BufferAccessError> {
        if !self.open {
            return Err(BufferAccessError::Closed);
        }
        if self.access_policy == BufferAccessPolicy::ReadOnly {
            return Err(BufferAccessError::ReadOnly);
        }
        if if_revision != self.revision {
            return Err(BufferAccessError::RevisionConflict);
        }

        let mut previous: Option<Range<usize>> = None;
        let mut changed = false;
        for edit in edits {
            let range = self.checked_range(edit.range)?;
            if let Some(previous) = &previous
                && (range.start < previous.start || range.start < previous.end)
            {
                return Err(BufferAccessError::InvalidEditBatch);
            }
            if self.buffer.read_range(range.clone()) != edit.text {
                changed = true;
            }
            previous = Some(range);
        }

        if !changed {
            return Ok(false);
        }
        self.commit_batch(edits.to_vec(), None);
        Ok(true)
    }

    /// Commit an editor command's edits as one undo step whose undo and redo
    /// restore `view`. Ranges are ascending, disjoint, on character
    /// boundaries, and in pre-commit coordinates.
    pub fn apply_edits_from_view(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        view: HistoryViewChange,
    ) -> Result<bool, BufferAccessError> {
        assert!(self.open, "cannot edit a closed buffer");
        if self.access_policy == BufferAccessPolicy::ReadOnly {
            return Err(BufferAccessError::ReadOnly);
        }
        let edits = edits
            .into_iter()
            .filter(|(range, text)| self.buffer.read_range(range.clone()) != *text)
            .map(|(range, text)| knot_protocol::TextEdit {
                range: ByteRange {
                    start_byte_offset: range.start,
                    end_byte_offset: range.end,
                },
                text,
            })
            .collect::<Vec<_>>();
        if edits.is_empty() {
            return Ok(false);
        }
        self.commit_batch(edits, Some(view));
        Ok(true)
    }

    /// Apply `edits`, ascending and disjoint, as one public commit that joins
    /// the last undo step, whose view then ends at `after`: an adjustment
    /// that belongs to the edit before it, such as the indentation a line
    /// break receives once the tree covers it.
    pub fn amend_last_edit_from_view(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        after: HistoryViewState,
    ) -> Result<bool, BufferAccessError> {
        assert!(self.open, "cannot edit a closed buffer");
        if self.access_policy == BufferAccessPolicy::ReadOnly {
            return Err(BufferAccessError::ReadOnly);
        }
        let edits: Vec<_> = edits
            .into_iter()
            .filter(|(range, text)| self.buffer.read_range(range.clone()) != *text)
            .map(|(range, text)| knot_protocol::TextEdit {
                range: ByteRange {
                    start_byte_offset: range.start,
                    end_byte_offset: range.end,
                },
                text,
            })
            .collect();
        if edits.is_empty() {
            return Ok(false);
        }
        let after_state = self.allocate_content_state();
        let seq = self.buffer.edit_seq();
        let ranges = || {
            edits.iter().map(|edit| {
                (
                    edit.range.start_byte_offset..edit.range.end_byte_offset,
                    edit.text.as_str(),
                )
            })
        };
        if !self
            .history
            .amend(&mut self.buffer, ranges(), after_state, Some(after))
        {
            let before_state = self.content_state;
            self.history
                .apply_batch(&mut self.buffer, ranges(), before_state, after_state, None);
        }
        self.content_state = after_state;
        self.observe_committed_edits(seq);
        let before_revision = self.revision;
        self.advance_revision();
        self.pending_changes.push_back(CommittedBufferChange {
            before_revision,
            revision: self.revision,
            edits,
        });
        Ok(true)
    }

    /// Whether the last syntax parse saw the current text, so another would
    /// change nothing (see [`SyntaxState::is_current`]). `false` without
    /// syntax.
    pub fn syntax_is_current(&self) -> bool {
        self.syntax.as_ref().is_some_and(SyntaxState::is_current)
    }

    /// How `row` indents from the indent query of the language there, at
    /// `indent` columns per level and `tab` per tab stop. `None` without
    /// syntax or an indent query.
    pub fn line_indent(&self, row: usize, indent: usize, tab: usize) -> Option<LineIndent> {
        self.syntax
            .as_ref()?
            .line_indent(&self.buffer.snapshot(), self, row, indent, tab)
    }

    /// Whether typing up to byte `col` of `row` completed a node that closes
    /// or branches an indented one at the start of the row's content, such
    /// as a typed `}`. `false` without syntax or an indent query.
    pub fn closes_line(&self, row: usize, col: usize) -> bool {
        self.syntax
            .as_ref()
            .is_some_and(|syntax| syntax.closes_line(&self.buffer.snapshot(), self, row, col))
    }

    fn commit_batch(
        &mut self,
        edits: Vec<knot_protocol::TextEdit>,
        view: Option<HistoryViewChange>,
    ) {
        let before_state = self.content_state;
        let after_state = self.allocate_content_state();
        let seq = self.buffer.edit_seq();
        self.history.apply_batch(
            &mut self.buffer,
            edits.iter().map(|edit| {
                (
                    edit.range.start_byte_offset..edit.range.end_byte_offset,
                    edit.text.as_str(),
                )
            }),
            before_state,
            after_state,
            view,
        );
        self.content_state = after_state;
        self.observe_committed_edits(seq);
        let before_revision = self.revision;
        self.advance_revision();
        self.pending_changes.push_back(CommittedBufferChange {
            before_revision,
            revision: self.revision,
            edits,
        });
    }

    /// Apply one editor-visible local replacement as one public commit.
    ///
    /// `TextBuffer::replace` may emit multiple primitive edit-log entries;
    /// that private cursor is deliberately independent of `revision`.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> Result<bool, BufferAccessError> {
        self.replace_recorded(range, text, None, None)
    }

    pub fn replace_from_view(
        &mut self,
        range: Range<usize>,
        text: &str,
        view: HistoryViewChange,
    ) -> Result<bool, BufferAccessError> {
        self.replace_recorded(range, text, None, Some(view))
    }

    fn replace_recorded(
        &mut self,
        range: Range<usize>,
        text: &str,
        grouping: Option<EditGrouping>,
        view: Option<HistoryViewChange>,
    ) -> Result<bool, BufferAccessError> {
        assert!(self.open, "cannot edit a closed buffer");
        if self.access_policy == BufferAccessPolicy::ReadOnly {
            return Err(BufferAccessError::ReadOnly);
        }
        Ok(self.commit_replacement(range, text, grouping, view))
    }

    /// Replace the complete text as a fresh buffer would hold it: no undo
    /// history, anchored ranges, contributions, marks, or pending changes
    /// survive. Language, document identity, and access policy are kept; the
    /// syntax tree is rebuilt from scratch. The revision advances, so the
    /// caller re-baselines any clean state recorded against the old one. For
    /// reusing a buffer in tests; production loads build a new model.
    #[cfg(any(test, feature = "test-support"))]
    pub fn reset_to_text(&mut self, text: &str) {
        assert!(self.open, "cannot reset a closed buffer");
        self.anchored_ranges.clear();
        self.contributions = ContributionRegistry::new();
        self.marks.clear();
        let syntax = self.syntax.take();
        let seq = self.buffer.edit_seq();
        self.buffer.replace(0..self.buffer.len(), text);
        self.observe_committed_edits(seq);
        self.set_syntax(syntax.as_ref().map(SyntaxState::restarted));
        self.history = EditHistory::default();
        self.history_view_restore = None;
        self.pending_changes.clear();
        self.line_changes.clear();
        self.committing_lines = None;
        self.snapshot_cache.get_mut().take();
        self.content_state = self.allocate_content_state();
        self.advance_revision();
    }

    /// Replace the complete text of a read-only generated buffer. Generated
    /// content is not an editable document, so this bypasses the access policy
    /// while still committing one public revision.
    pub fn replace_generated_text(&mut self, text: &str) -> bool {
        assert!(self.open, "cannot edit a closed buffer");
        assert!(
            self.access_policy == BufferAccessPolicy::ReadOnly,
            "generated replacement requires a read-only buffer"
        );
        self.replace_with_text(text)
    }

    /// Make the text `text` as its owner does, whatever the access policy,
    /// with the one edit that changes the differing middle, so positions
    /// outside it keep their place. Returns whether the text changed.
    pub fn replace_with_text(&mut self, text: &str) -> bool {
        assert!(self.open, "cannot edit a closed buffer");
        let current = self.text();
        let mut start = current
            .bytes()
            .zip(text.bytes())
            .take_while(|(left, right)| left == right)
            .count();
        while !current.is_char_boundary(start) || !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut suffix = current[start..]
            .bytes()
            .rev()
            .zip(text[start..].bytes().rev())
            .take_while(|(left, right)| left == right)
            .count();
        while !current.is_char_boundary(current.len() - suffix)
            || !text.is_char_boundary(text.len() - suffix)
        {
            suffix -= 1;
        }
        self.commit_replacement(
            start..current.len() - suffix,
            &text[start..text.len() - suffix],
            None,
            None,
        )
    }

    fn commit_replacement(
        &mut self,
        range: Range<usize>,
        text: &str,
        grouping: Option<EditGrouping>,
        view: Option<HistoryViewChange>,
    ) -> bool {
        if range.is_empty() && text.is_empty() {
            return false;
        }
        let edit = knot_protocol::TextEdit {
            range: ByteRange {
                start_byte_offset: range.start,
                end_byte_offset: range.end,
            },
            text: text.into(),
        };
        let before_state = self.content_state;
        let after_state = self.allocate_content_state();
        let seq = self.buffer.edit_seq();
        self.history.apply_replace(
            &mut self.buffer,
            (range, text),
            grouping,
            Instant::now(),
            (before_state, after_state),
            view,
        );
        self.content_state = after_state;
        self.observe_committed_edits(seq);
        let before_revision = self.revision;
        self.advance_revision();
        self.pending_changes.push_back(CommittedBufferChange {
            before_revision,
            revision: self.revision,
            edits: vec![edit],
        });
        true
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn replace_grouped(
        &mut self,
        range: Range<usize>,
        text: &str,
        grouping: EditGrouping,
    ) -> Result<bool, BufferAccessError> {
        self.replace_recorded(range, text, Some(grouping), None)
    }

    pub fn replace_grouped_from_view(
        &mut self,
        range: Range<usize>,
        text: &str,
        grouping: EditGrouping,
        view: HistoryViewChange,
    ) -> Result<bool, BufferAccessError> {
        self.replace_recorded(range, text, Some(grouping), Some(view))
    }

    pub fn break_history_group(&mut self) {
        self.history.break_group();
    }

    /// Make every commit until the group ends one undo step. `false` when a
    /// group is already open.
    /// `view` is the selection of the view opening the group, which undoing
    /// the step restores.
    pub fn begin_undo_group(
        &mut self,
        owner: ExtensionKey,
        view: Option<HistoryViewState>,
    ) -> bool {
        assert!(self.open, "cannot edit a closed buffer");
        self.history.begin_open_group(owner, view)
    }

    /// End the open undo group if `owner` holds it, with `view_after` the
    /// opening view's selection now, which redoing the step restores.
    pub fn end_undo_group(
        &mut self,
        owner: ExtensionKey,
        view_after: Option<HistoryViewState>,
    ) -> bool {
        self.history.end_open_group(owner, view_after)
    }

    pub fn undo(&mut self) -> Result<bool, BufferAccessError> {
        self.replay_history(true)
    }

    pub fn redo(&mut self) -> Result<bool, BufferAccessError> {
        self.replay_history(false)
    }

    fn replay_history(&mut self, undo: bool) -> Result<bool, BufferAccessError> {
        assert!(self.open, "cannot edit a closed buffer");
        if self.access_policy == BufferAccessPolicy::ReadOnly {
            return Err(BufferAccessError::ReadOnly);
        }
        let seq = self.buffer.edit_seq();
        let state = if undo {
            self.history.undo(&mut self.buffer)
        } else {
            self.history.redo(&mut self.buffer)
        };
        let Some(state) = state else {
            return Ok(false);
        };
        self.content_state = state.content_state;
        let view_state = state.view_state;
        let edit = self.covering_edit(seq);
        self.observe_committed_edits(seq);
        let before_revision = self.revision;
        self.advance_revision();
        if let Some(view_state) = view_state {
            self.history_replay_generation = self
                .history_replay_generation
                .checked_add(1)
                .expect("history replay generation overflowed");
            self.history_view_restore = Some(HistoryViewRestore {
                generation: self.history_replay_generation,
                revision: self.revision,
                state: view_state,
            });
        }
        self.pending_changes.push_back(CommittedBufferChange {
            before_revision,
            revision: self.revision,
            edits: vec![edit],
        });
        Ok(true)
    }

    pub fn history_view_restore(&self) -> Option<&HistoryViewRestore> {
        self.history_view_restore
            .as_ref()
            .filter(|restore| restore.revision == self.revision)
    }

    pub fn take_pending_change(&mut self) -> Option<CommittedBufferChange> {
        self.pending_changes.pop_front()
    }

    fn advance_revision(&mut self) {
        self.snapshot_cache.get_mut().take();
        self.revision = self
            .revision
            .checked_add(1)
            .expect("public buffer revision overflowed");
        self.revision_content_states.push(self.content_state);
        if let Some(change) = self.committing_lines.take() {
            if self.line_changes.len() == LINE_CHANGE_HISTORY {
                self.line_changes.pop_front();
            }
            self.line_changes.push_back((self.revision, change));
        }
    }

    fn allocate_content_state(&mut self) -> u64 {
        let state = self.next_content_state;
        self.next_content_state = self
            .next_content_state
            .checked_add(1)
            .expect("buffer content identity space exhausted");
        state
    }

    pub fn close(&mut self) {
        self.history.end_any_open_group();
        self.snapshot_cache.get_mut().take();
        self.anchored_ranges = AnchoredRangeStore::new();
        self.contributions = ContributionRegistry::new();
        self.pending_changes.clear();
        self.syntax = None;
        self.open = false;
    }

    /// One replacement, in pre-edit coordinates, covering every primitive
    /// applied since `seq`. Reads only the replaced span.
    fn covering_edit(&self, seq: usize) -> knot_protocol::TextEdit {
        // `start..end` is the changed span in current coordinates, and
        // `before_len` its length before the first primitive.
        let mut span: Option<(usize, usize, usize)> = None;
        for edit in self.buffer.edits_since(seq) {
            let (at, removed, inserted) = match edit {
                BufferEdit::Insert {
                    at, inserted_len, ..
                } => (*at, 0, *inserted_len),
                BufferEdit::Delete { range, .. } => (range.start, range.len(), 0),
            };
            span = Some(match span {
                None => (at, at + inserted, removed),
                Some((start, end, before_len)) => {
                    let new_start = start.min(at);
                    let new_end = end.max(at + removed);
                    let before_len = before_len + (start - new_start) + (new_end - end);
                    (new_start, new_end + inserted - removed, before_len)
                }
            });
        }
        let (start, end, before_len) = span.expect("history replay applied no primitive");
        knot_protocol::TextEdit {
            range: ByteRange {
                start_byte_offset: start,
                end_byte_offset: start + before_len,
            },
            text: self.read(start..end),
        }
    }

    #[cfg(test)]
    fn edit_seq(&self) -> usize {
        self.buffer.edit_seq()
    }
}

/// Recoverable failures while accessing a foreground-owned buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufferAccessError {
    Closed,
    ReadOnly,
    InvalidRange,
    InvalidEditBatch,
    RevisionConflict,
}

mod find;
mod folds;
mod query;
mod symbols;
mod textobjects;
mod window;

pub use find::{FindError, FindMatches, MAX_FIND_MATCHES, ReplaceOutcome, Replacements};
pub use query::{FindOptions, FindQuery};
pub use window::WINDOWED_SYNTAX_LEN;

/// Foreground-authoritative buffer-change subscriptions.
pub struct BufferSubscriptionRegistry {
    next_subscription: u64,
    subscriptions: HashMap<BufferSubscriptionId, BufferSubscription>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BufferSubscription {
    pub id: BufferSubscriptionId,
    pub buffer: BufferHandle,
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
}

impl BufferSubscriptionRegistry {
    pub fn new() -> Self {
        Self {
            next_subscription: 1,
            subscriptions: HashMap::new(),
        }
    }

    pub fn subscribe(
        &mut self,
        buffer: BufferHandle,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> BufferSubscriptionId {
        let id = BufferSubscriptionId::new(self.next_subscription);
        self.next_subscription = self
            .next_subscription
            .checked_add(1)
            .expect("subscription space exhausted");
        self.subscriptions.insert(
            id,
            BufferSubscription {
                id,
                buffer,
                extension,
                lifecycle,
            },
        );
        id
    }

    pub fn unsubscribe(
        &mut self,
        id: BufferSubscriptionId,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) -> bool {
        if self.subscriptions.get(&id).is_some_and(|subscription| {
            subscription.extension == extension && subscription.lifecycle == lifecycle
        }) {
            self.subscriptions.remove(&id);
            true
        } else {
            false
        }
    }

    pub fn for_buffer(
        &self,
        buffer: BufferHandle,
    ) -> impl Iterator<Item = BufferSubscription> + '_ {
        self.subscriptions
            .values()
            .copied()
            .filter(move |subscription| subscription.buffer == buffer)
    }

    pub fn remove_lifecycle(&mut self, extension: ExtensionId, lifecycle: ExtensionLifecycleId) {
        self.subscriptions.retain(|_, subscription| {
            subscription.extension != extension || subscription.lifecycle != lifecycle
        });
    }

    pub fn remove_buffer(&mut self, buffer: BufferHandle) {
        self.subscriptions
            .retain(|_, subscription| subscription.buffer != buffer);
    }
}

impl Default for BufferSubscriptionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;

impl LineSource for BufferModel {
    fn line(&self, row: usize) -> String {
        let mut line = self.buffer.read_range(self.line_range(row));
        if line.ends_with('\r') && row + 1 < self.line_count() {
            line.pop();
        }
        line
    }

    fn line_start(&self, row: usize) -> usize {
        self.line_range(row).start
    }
}
