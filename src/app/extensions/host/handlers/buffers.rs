//! Buffer reads and edits, marks, buffer contributions, and package buffers.

use super::*;

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct SnapshotArguments {
    pub buffer: BufferHandle,
    pub range: Option<ByteRange>,
}
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct EditArguments {
    pub buffer: BufferHandle,
    pub edits: Vec<TextEdit>,
    pub if_revision: u64,
}
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct BufferArguments {
    pub buffer: BufferHandle,
}
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct SubscriptionArguments {
    pub subscription: BufferSubscriptionId,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ContributionArguments {
    pub buffer: BufferHandle,
    pub contributions: Vec<EditorContribution>,
    pub if_revision: u64,
}
impl HostArguments for ContributionArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            buffer: BufferHandle::new(reader.integer(2)?),
            contributions: reader.contributions(3)?,
            if_revision: reader.integer(4)?,
        })
    }
}

#[host_operation("snapshot")]
pub(crate) async fn snapshot(
    context: HostContext,
    arguments: SnapshotArguments,
) -> Result<TextSnapshot, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.snapshot(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct LineArguments {
    pub buffer: BufferHandle,
    pub line: u64,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct OffsetArguments {
    pub buffer: BufferHandle,
    pub offset: u64,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct MarkArguments {
    pub buffer: BufferHandle,
    pub mark: u64,
}
#[host_operation("lineCount")]
pub(crate) async fn line_count(
    context: HostContext,
    arguments: BufferArguments,
) -> Result<u64, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| Ok(model.line_count() as u64),
        )
    })?
}

/// A 0-based line's range without its `\n` or `\r\n` terminator.
#[host_operation("lineRange")]
pub(crate) async fn line_range(
    context: HostContext,
    arguments: LineArguments,
) -> Result<ByteRange, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| {
                let range = model
                    .line_content_range(arguments.line)
                    .ok_or(BufferError::InvalidRange)?;
                Ok(ByteRange {
                    start_byte_offset: range.start,
                    end_byte_offset: range.end,
                })
            },
        )
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct LinesArguments {
    pub buffer: BufferHandle,
    pub first: u64,
    pub last: u64,
}
/// Lines `first` through `last` (0-based, inclusive), each with its text
/// without terminator and its byte start.
#[host_operation("lines")]
pub(crate) async fn lines(
    context: HostContext,
    arguments: LinesArguments,
) -> Result<Vec<LineItem>, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| {
                let lines = model
                    .lines_between(arguments.first, arguments.last)
                    .ok_or(BufferError::InvalidRange)?;
                Ok(lines.into_iter().map(LineItem::from).collect())
            },
        )
    })?
}

/// The 0-based line holding a byte offset on a character boundary.
#[host_operation("lineAt")]
pub(crate) async fn line_at(
    context: HostContext,
    arguments: OffsetArguments,
) -> Result<u64, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| {
                let line = model
                    .line_at_offset(arguments.offset)
                    .ok_or(BufferError::InvalidRange)?;
                Ok(line as u64)
            },
        )
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct FindArguments {
    pub buffer: BufferHandle,
    pub query: String,
    #[argument(default)]
    pub case_sensitive: bool,
    #[argument(default)]
    pub whole_word: bool,
    #[argument(default)]
    pub regex: bool,
    #[argument(default)]
    pub per_line: bool,
    pub range: Option<ByteRange>,
    pub limit: Option<Count>,
}

/// The most matches a `find` returns when it gives no limit.
const DEFAULT_FIND_LIMIT: usize = 1000;
/// The matches of a query, in order, with the revision searched.
#[host_operation("find")]
pub(crate) async fn find(
    context: HostContext,
    arguments: FindArguments,
) -> Result<FindResult, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| {
                let options = knot_model::buffer::FindOptions {
                    case_sensitive: arguments.case_sensitive,
                    whole_word: arguments.whole_word,
                    regex: arguments.regex,
                    per_line: arguments.per_line,
                };
                let limit = arguments
                    .limit
                    .map_or(DEFAULT_FIND_LIMIT, Count::saturating_size);
                let found = model.find(&arguments.query, options, arguments.range, limit)?;
                Ok(FindResult {
                    revision: model.revision(),
                    matches: found
                        .ranges
                        .into_iter()
                        .map(|range| ByteRange {
                            start_byte_offset: range.start,
                            end_byte_offset: range.end,
                        })
                        .collect(),
                    more: found.more,
                })
            },
        )
    })?
}

/// One side of a diff: text, or a buffer read natively.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DiffSide {
    Text(String),
    Buffer(BufferHandle),
}

impl ArgumentValue for DiffSide {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        match reader.text() {
            Some(text) => Ok(Self::Text(text)),
            None => BufferHandle::decode(reader).map(Self::Buffer),
        }
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!(
            "{} | {}",
            String::typescript(types),
            BufferHandle::typescript(types)
        )
    }
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct DiffArguments {
    pub old: DiffSide,
    pub new: DiffSide,
    #[argument(default)]
    pub ignore_whitespace: bool,
    #[argument(default)]
    pub inline: bool,
}
/// The line hunks that turn one text or buffer into another, with the changed
/// words inside replacement hunks when `inline` is set. Buffer sides are
/// copied on the foreground; the comparison runs on the background executor.
#[host_operation("diff")]
pub(crate) async fn diff(
    context: HostContext,
    arguments: DiffArguments,
) -> Result<DiffResult, BufferError> {
    let request = context.request;
    let (old, new) = context.foreground(|host, cx| {
        let commands = &host.commands;
        let mut read = |side: DiffSide| match side {
            DiffSide::Text(text) => Ok((text, None)),
            DiffSide::Buffer(buffer) => host.buffers.read_model(
                &request,
                buffer,
                || commands.is_cancelled(request.invocation),
                cx,
                |model| Ok((model.text(), Some(model.revision()))),
            ),
        };
        let old = read(arguments.old)?;
        let new = read(arguments.new)?;
        Ok::<_, BufferError>((old, new))
    })??;
    let options = knot_model::diff::DiffOptions {
        ignore_whitespace: arguments.ignore_whitespace,
    };
    let (old_text, old_revision) = old;
    let (new_text, new_revision) = new;
    let inline = arguments.inline;
    let hunks = context
        .application
        .background_executor()
        .spawn(async move {
            let bytes = |ranges: Vec<std::ops::Range<usize>>| {
                ranges
                    .into_iter()
                    .map(|range| ByteRange {
                        start_byte_offset: range.start,
                        end_byte_offset: range.end,
                    })
                    .collect::<Vec<_>>()
            };
            knot_model::diff::line_hunks(&old_text, &new_text, options)
                .into_iter()
                .map(|hunk| {
                    let inner = inline
                        .then(|| {
                            knot_model::diff::hunk_inline_ranges(
                                &old_text, &new_text, &hunk, options,
                            )
                        })
                        .flatten();
                    let (old_ranges, new_ranges) = match inner {
                        Some((old, new)) => (Some(bytes(old)), Some(bytes(new))),
                        None => (None, None),
                    };
                    (hunk, old_ranges, new_ranges)
                })
                .collect::<Vec<_>>()
        })
        .await;
    // Fails when the invocation was cancelled while the comparison ran.
    context.foreground(|_, _| ())?;
    let range = |range: std::ops::Range<u32>| LineRange {
        start: range.start,
        end: range.end,
    };
    Ok(DiffResult {
        hunks: hunks
            .into_iter()
            .map(|(hunk, old_ranges, new_ranges)| DiffHunk {
                old: range(hunk.old),
                new: range(hunk.new),
                old_ranges,
                new_ranges,
            })
            .collect(),
        old_revision,
        new_revision,
    })
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ReplaceArguments {
    pub buffer: BufferHandle,
    pub query: String,
    pub replacement: String,
    #[argument(default)]
    pub case_sensitive: bool,
    #[argument(default)]
    pub whole_word: bool,
    #[argument(default)]
    pub regex: bool,
    #[argument(default)]
    pub per_line: bool,
    pub range: Option<ByteRange>,
    pub limit: Option<Count>,
    pub if_revision: Option<u64>,
}
/// Replace the matches of a query in one commit: one undo step and one change
/// notification. The result carries the revision after it, the number of
/// replacements, and whether more matches remained.
#[host_operation("replace")]
pub(crate) async fn replace(
    context: HostContext,
    arguments: ReplaceArguments,
) -> Result<ReplaceResult, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.replace_matches(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

/// The word segment at an offset, or `None` on a line without text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WordResult(pub Option<WordSegment>);
impl HostSuccess for WordResult {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self.0)
    }
}

/// The word, separator run, or whitespace run at a byte offset on a
/// character boundary.
#[host_operation("wordAt")]
pub(crate) async fn word_at(
    context: HostContext,
    arguments: OffsetArguments,
) -> Result<WordResult, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| {
                let offset = model
                    .text_offset(arguments.offset)
                    .ok_or(BufferError::InvalidRange)?;
                Ok(WordResult(knot_model::editor::word_at(model, offset).map(
                    |(range, class)| WordSegment {
                        range: ByteRange {
                            start_byte_offset: range.start,
                            end_byte_offset: range.end,
                        },
                        kind: match class {
                            knot_model::editor::WordClass::Word => WordKind::Word,
                            knot_model::editor::WordClass::Separator => WordKind::Separator,
                            knot_model::editor::WordClass::Whitespace => WordKind::Space,
                        },
                    },
                )))
            },
        )
    })?
}

/// A position that follows edits, or `None` once its text is gone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MarkPosition(pub Option<u64>);
impl HostSuccess for MarkPosition {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self.0)
    }
}

/// Create a lifecycle-owned mark at a byte offset on a character boundary.
#[host_operation("createMark")]
pub(crate) async fn create_mark(
    context: HostContext,
    arguments: OffsetArguments,
) -> Result<u64, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        let offset = usize::try_from(arguments.offset).map_err(|_| BufferError::InvalidRange)?;
        host.buffers.create_mark(
            &request,
            arguments.buffer,
            offset,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

/// The current byte offset of a mark, or null once its text was deleted.
#[host_operation("markPosition")]
pub(crate) async fn mark_position(
    context: HostContext,
    arguments: MarkArguments,
) -> Result<MarkPosition, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        let source = crate::app::model::ContributionSource {
            extension: request.extension,
            lifecycle: request.lifecycle,
        };
        host.buffers.read_model(
            &request,
            arguments.buffer,
            || commands.is_cancelled(request.invocation),
            cx,
            |model| {
                Ok(MarkPosition(
                    model
                        .mark_position(source, arguments.mark)
                        .map(|offset| offset as u64),
                ))
            },
        )
    })?
}

/// Remove a mark; one already gone is not an error.
#[host_operation("disposeMark")]
pub(crate) async fn dispose_mark(
    context: HostContext,
    arguments: MarkArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.dispose_mark(
            &request,
            arguments.buffer,
            arguments.mark,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[host_operation("applyEdits")]
pub(crate) async fn apply_edits(
    context: HostContext,
    arguments: EditArguments,
) -> Result<u64, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.apply_edits(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[host_operation("subscribeBufferChanges")]
pub(crate) async fn subscribe_buffer_changes(
    context: HostContext,
    arguments: BufferArguments,
) -> Result<BufferSubscriptionId, BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.subscribe_buffer_changes(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[host_operation("unsubscribeBufferChanges")]
pub(crate) async fn unsubscribe_buffer_changes(
    context: HostContext,
    arguments: SubscriptionArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.unsubscribe_buffer_changes(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[host_operation("replaceEditorContributions")]
pub(crate) async fn replace_editor_contributions(
    context: HostContext,
    arguments: ContributionArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.replace_editor_contributions(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[host_operation("disposeEditorContributions")]
pub(crate) async fn dispose_editor_contributions(
    context: HostContext,
    arguments: BufferArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let commands = &host.commands;
        host.buffers.dispose_editor_contributions(
            &request,
            arguments,
            || commands.is_cancelled(request.invocation),
            cx,
        )
    })?
}

#[derive(Debug, HostError)]
pub(crate) enum CreateBufferError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "StorageUnavailable", message = "Storage {database}: {cause}")]
    Unavailable { database: String, cause: String },
    #[error(code = "PersistKeyInUse", message = "PersistKeyInUse")]
    PersistKeyInUse,
}

impl From<AccessError> for CreateBufferError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl From<RecordError> for CreateBufferError {
    fn from(error: RecordError) -> Self {
        match error {
            RecordError::Access(error) => Self::Access(error),
            RecordError::Unavailable { database, cause } => Self::Unavailable { database, cause },
        }
    }
}

impl From<StorageError> for CreateBufferError {
    fn from(error: StorageError) -> Self {
        RecordError::from(error).into()
    }
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = CreateBufferArguments::check)]
pub(crate) struct CreateBufferArguments {
    #[argument(default)]
    text: String,
    language: Option<String>,
    #[argument(default)]
    read_only: bool,
    persist: Option<String>,
}

impl CreateBufferArguments {
    fn check(&self) -> Result<(), DecodeError> {
        if self.read_only && self.persist.is_some() {
            return Err(
                DecodeError::invalid("requires a buffer that is not read-only").within("persist"),
            );
        }
        Ok(())
    }
}
/// Create a buffer outside document identity, owned by the calling
/// lifecycle. A persist key starts it from the text stored under that key.
#[host_operation("createBuffer")]
async fn create_buffer(
    context: HostContext,
    arguments: CreateBufferArguments,
) -> Result<u64, CreateBufferError> {
    let stored = match &arguments.persist {
        Some(key) => context
            .records()?
            .read(extension_buffers::persist_record(key))
            .await?
            .and_then(|value| match value {
                serde_json::Value::String(text) => Some(text),
                _ => None,
            }),
        None => None,
    };
    let request = context.request;
    let spec = extension_buffers::BufferSpec {
        text: arguments.text,
        language: arguments.language,
        read_only: arguments.read_only,
        persist: arguments.persist,
    };
    context
        .foreground(|host, cx| host.create_extension_buffer(&request, spec, stored, cx))?
        .map(|handle| handle.value())
        .map_err(|_| CreateBufferError::PersistKeyInUse)
}

/// End a buffer a package created, keeping its persisted text.
#[host_operation("disposeBuffer")]
async fn dispose_buffer(
    context: HostContext,
    arguments: BufferArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| host.dispose_extension_buffer(&request, arguments.buffer, cx))?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = BufferTextArguments::check)]
pub(crate) struct BufferTextArguments {
    buffer: BufferHandle,
    text: String,
    /// The command each line runs, from the first line on.
    #[argument(default)]
    line_actions: Vec<Option<knot_protocol::ContributionCommand>>,
}

impl BufferTextArguments {
    fn check(&self) -> Result<(), DecodeError> {
        if self.line_actions.len() > self.text.split('\n').count() {
            return Err(
                DecodeError::invalid("has more entries than the text has lines")
                    .within("lineActions"),
            );
        }
        Ok(())
    }
}
/// Replace the text of a buffer the package owns, with the command each line
/// of a read-only buffer runs.
#[host_operation("setBufferText")]
async fn set_buffer_text(
    context: HostContext,
    arguments: BufferTextArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.set_extension_buffer_text(
            &request,
            arguments.buffer,
            &arguments.text,
            knot_model::line_actions::LineActions::new(arguments.line_actions),
            cx,
        )
    })?
}

/// Remove the text a buffer persisted.
#[host_operation("clearPersistedBuffer")]
async fn clear_persisted_buffer(
    context: HostContext,
    arguments: BufferArguments,
) -> Result<(), BufferError> {
    let request = context.request;
    context.foreground(|host, cx| host.clear_persisted_buffer(&request, arguments.buffer, cx))?
}
