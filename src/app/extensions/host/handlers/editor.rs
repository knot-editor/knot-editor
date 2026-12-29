//! Editor handles: selection, decorations, bars, popovers, zones, scrolling, and folds.

use super::*;

/// What an editor operation acts through: a command's captured target, or a
/// long-lived handle bound to one tab presentation. Handles travel as
/// `EDITOR_HANDLE_AUTHORITY + id`, above every invocation ID and still exact
/// in a JavaScript number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EditorAuthority {
    Command(CommandInvocationId),
    Handle(u64),
}

const EDITOR_HANDLE_AUTHORITY: u64 = 1 << 52;

impl EditorAuthority {
    pub(crate) fn handle_wire(id: u64) -> u64 {
        EDITOR_HANDLE_AUTHORITY + id
    }

    fn decode(reader: &mut dyn ArgumentReader, index: usize) -> Result<Self, DecodeError> {
        let value = reader.integer(index)?;
        Ok(match value.checked_sub(EDITOR_HANDLE_AUTHORITY) {
            Some(id) => Self::Handle(id),
            None => Self::Command(CommandInvocationId::new(value)),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditorArguments {
    pub authority: EditorAuthority,
}
impl HostArguments for EditorArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
        })
    }
}

/// The editor view an editor handle binds to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditorViewArguments {
    pub target: knot_protocol::ViewNodeTarget,
}

impl HostArguments for EditorViewArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: knot_protocol::ViewNodeTarget {
                window: knot_protocol::WindowTarget {
                    window: reader.text(2, "window must be text")?,
                },
                view: reader.text(3, "view must be text")?,
            },
        })
    }
}

/// Bind a long-lived editor handle to the editor view a view node target
/// names, returning its authority.
#[host_operation("openEditor")]
pub(crate) async fn open_editor(
    context: HostContext,
    arguments: EditorViewArguments,
) -> Result<u64, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| host.open_editor(owner, &arguments.target, cx))?
}

/// Start selection notifications for a handle.
#[host_operation("watchEditorSelection")]
pub(crate) async fn watch_editor_selection(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.watch_editor_selection(&request, arguments.authority, cx))?
}

/// The selection a notification carries; `None` once the handle is gone.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct AcknowledgedSelection(pub Option<EditorSelection>);
impl HostSuccess for AcknowledgedSelection {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A selection notification's listener turn began: returns the selection;
/// see `SelectionWatch`.
#[host_operation("acknowledgeEditorSelection")]
pub(crate) async fn acknowledge_editor_selection(
    context: HostContext,
    arguments: SelectionArguments,
) -> Result<AcknowledgedSelection, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        AcknowledgedSelection(host.acknowledge_editor_selection(
            owner,
            arguments.authority,
            arguments.lines,
            cx,
        ))
    })
}

/// Release a handle. A handle the tab already invalidated is not an error.
#[host_operation("releaseEditor")]
pub(crate) async fn release_editor(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        if let EditorAuthority::Handle(id) = arguments.authority {
            host.release_editor(owner, id, cx);
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UndoGroupArguments {
    pub group: u64,
}
impl HostArguments for UndoGroupArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            group: reader.integer(2)?,
        })
    }
}

/// Open an undo group on the editor's buffer for the caller's lifecycle,
/// returning its identity. Every commit to the buffer joins one undo step
/// until the group ends.
#[host_operation("editorBeginUndoGroup")]
pub(crate) async fn editor_begin_undo_group(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<u64, EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        host.begin_undo_group(owner, editor, arguments.authority, cx)
            .ok_or(EditorError::OperationInProgress)
    })?
}

/// End an undo group. A group that already ended is not an error.
#[host_operation("editorEndUndoGroup")]
pub(crate) async fn editor_end_undo_group(
    context: HostContext,
    arguments: UndoGroupArguments,
) -> Result<(), AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| host.end_undo_group(owner, arguments.group, cx))
}

/// Start recording the input the editor receives for the caller's lifecycle,
/// returning the recording's identity.
#[host_operation("editorBeginRecording")]
pub(crate) async fn editor_begin_recording(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<u64, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        Ok(host.begin_recording(owner, editor, arguments.authority, cx))
    })?
}

/// The commands a finished recording collected, as JSON.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordedCommands(pub Vec<knot_model::editor::RecordedCommand>);
impl HostSuccess for RecordedCommands {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(
            self.0
                .into_iter()
                .map(|entry| {
                    serde_json::json!({ "command": entry.command, "arguments": entry.arguments })
                })
                .collect::<Vec<_>>(),
        )
    }
}

/// End a recording and return its entries. A recording that already ended
/// returns none.
#[host_operation("editorEndRecording")]
pub(crate) async fn editor_end_recording(
    context: HostContext,
    arguments: UndoGroupArguments,
) -> Result<RecordedCommands, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context
        .foreground(|host, cx| RecordedCommands(host.finish_recording(owner, arguments.group, cx)))
}

#[derive(Debug, HostError)]
pub(crate) enum EditorError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "InvalidRange", message = "InvalidRange")]
    InvalidRange,
    #[error(code = "OperationInProgress", message = "OperationInProgress")]
    OperationInProgress,
    #[error(code = "RevisionConflict", message = "RevisionConflict")]
    RevisionConflict,
    #[error(code = "BufferClosed", message = "BufferClosed")]
    BufferClosed,
}
impl From<AccessError> for EditorError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

/// A selection's ends as UTF-8 byte offsets, equal for a bare caret, with the
/// caret's line and the lines around it when the read asked for them.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditorSelection {
    pub anchor: usize,
    pub caret: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<LineItem>>,
}
impl HostSuccess for EditorSelection {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// One line of text and where it starts, in UTF-8 bytes.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LineItem {
    pub line: usize,
    pub start_byte_offset: usize,
    pub text: String,
}
impl From<knot_model::buffer::LineText> for LineItem {
    fn from(line: knot_model::buffer::LineText) -> Self {
        Self {
            line: line.line,
            start_byte_offset: line.start,
            text: line.text,
        }
    }
}

/// The editor's selection, with `lines` lines around the caret when asked.
pub(crate) fn read_selection(
    editor: &Entity<crate::app::editor::Editor>,
    lines: Option<u64>,
    cx: &App,
) -> EditorSelection {
    let editor = editor.read(cx);
    let (anchor, caret) = editor.selection(cx);
    let around = lines.map(|radius| {
        let radius = usize::try_from(radius).unwrap_or(usize::MAX);
        editor.model().read(cx).lines_around(caret, radius)
    });
    let (line, lines) = match around {
        Some((line, lines)) => (
            Some(line),
            Some(lines.into_iter().map(LineItem::from).collect()),
        ),
        None => (None, None),
    };
    EditorSelection {
        anchor,
        caret,
        line,
        lines,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SelectionArguments {
    pub authority: EditorAuthority,
    pub lines: Option<u64>,
}
impl HostArguments for SelectionArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            lines: reader.optional_integer(3)?,
        })
    }
}

#[host_operation("editorSelection")]
pub(crate) async fn editor_selection(
    context: HostContext,
    arguments: SelectionArguments,
) -> Result<EditorSelection, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        Ok(read_selection(&editor, arguments.lines, cx))
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PreparePasteArguments {
    pub authority: EditorAuthority,
    pub text: String,
    pub range: Option<(u64, u64)>,
}
impl HostArguments for PreparePasteArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let text = reader.text(3, "text must be text")?;
        let range = match (reader.optional_integer(4)?, reader.optional_integer(5)?) {
            (Some(start), Some(end)) => Some((start, end)),
            (None, None) => None,
            _ => return Err(DecodeError::Range("range needs a start and an end")),
        };
        Ok(Self {
            authority,
            text,
            range,
        })
    }
}

/// The text pasting `text` over a range of the captured editor inserts: the
/// language's paste provider's answer, or `text` when there is none. The
/// editor is not changed.
#[host_operation("editorPreparePaste")]
pub(crate) async fn editor_prepare_paste(
    context: HostContext,
    arguments: PreparePasteArguments,
) -> Result<String, EditorError> {
    let request = context.request;
    let text = arguments.text.clone();
    let call = context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let editor = editor.read(cx);
        let buffer = editor.model();
        let range = match arguments.range {
            Some((start, end)) => Some(
                buffer
                    .read(cx)
                    .checked_range(ByteRange {
                        start_byte_offset: start as usize,
                        end_byte_offset: end as usize,
                    })
                    .map_err(|_| EditorError::InvalidRange)?,
            ),
            None => None,
        };
        let Some(paste) = editor.paste_request(&arguments.text, range, cx) else {
            return Ok(None);
        };
        let documents = cx.global::<crate::app::documents::ApplicationDocuments>();
        let Some(document) = documents
            .0
            .read(cx)
            .documents()
            .find(|document| document.model() == buffer)
        else {
            return Ok(None);
        };
        Ok::<_, EditorError>(host.paste_provider_call(document, None, &paste, cx))
    })??;
    let Some(execution) = call else {
        return Ok(text);
    };
    let answer = knot_model::editor::PasteRequest::answer(execution.settle().await);
    Ok(answer.unwrap_or(text))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetSelectionArguments {
    pub authority: EditorAuthority,
    pub anchor: u64,
    pub caret: u64,
    pub reveal: crate::app::editor::Reveal,
    /// Announce the move as a jump, however short.
    pub jump: bool,
}
impl HostArguments for SetSelectionArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            anchor: reader.integer(3)?,
            caret: reader.integer(4)?,
            reveal: decode_reveal(&reader.text(5, "reveal must be text")?)?,
            jump: reader
                .optional_boolean(6, "jump must be a boolean")?
                .unwrap_or(false),
        })
    }
}

pub(super) fn decode_reveal(text: &str) -> Result<crate::app::editor::Reveal, DecodeError> {
    use crate::app::editor::Reveal;
    match text {
        "nearest" => Ok(Reveal::Nearest),
        "center" => Ok(Reveal::Center),
        "always-center" => Ok(Reveal::AlwaysCenter),
        "top" => Ok(Reveal::Top),
        "bottom" => Ok(Reveal::Bottom),
        _ => Err(DecodeError::Range(
            "reveal must be nearest, center, always-center, top, or bottom",
        )),
    }
}

/// Move the captured editor's selection. Offsets must lie on character
/// boundaries within the text.
#[host_operation("editorSetSelection")]
pub(crate) async fn editor_set_selection(
    context: HostContext,
    arguments: SetSelectionArguments,
) -> Result<(), EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let moved = editor.update(cx, |editor, cx| {
            let anchor = (arguments.anchor, arguments.caret, arguments.reveal);
            if arguments.jump {
                editor.jumping(cx, |editor, cx| {
                    editor.set_selection_checked(anchor.0, anchor.1, anchor.2, cx)
                })
            } else {
                editor.set_selection_checked(anchor.0, anchor.1, anchor.2, cx)
            }
        });
        moved.then_some(()).ok_or(EditorError::InvalidRange)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetKeyContextArguments {
    pub authority: EditorAuthority,
    pub name: String,
    pub active: bool,
}
impl HostArguments for SetKeyContextArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let name = reader.text(3, "key context must be text")?;
        if name.is_empty() {
            return Err(DecodeError::Range("key context must not be empty"));
        }
        let active = reader
            .optional_boolean(4, "key context active must be a boolean")?
            .ok_or(DecodeError::Type("key context active must be a boolean"))?;
        Ok(Self {
            authority,
            name,
            active,
        })
    }
}

/// Set or clear the caller's key context on the captured editor. The
/// context lasts until cleared, the view closes, or the caller's lifecycle
/// ends.
#[host_operation("editorSetKeyContext")]
pub(crate) async fn editor_set_key_context(
    context: HostContext,
    arguments: SetKeyContextArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        host.set_editor_key_context(owner, editor, &arguments.name, arguments.active, cx);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetDecorationsArguments {
    pub authority: EditorAuthority,
    pub items: Vec<knot_model::editor::ViewDecoration>,
    pub if_revision: u64,
}
impl HostArguments for SetDecorationsArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let items = reader
            .contributions(3)?
            .into_iter()
            .map(|contribution| match contribution {
                EditorContribution {
                    range,
                    decoration,
                    gutter,
                    command: None,
                    change: None,
                    virtual_text,
                } if decoration.is_some() || gutter.is_some() || virtual_text.is_some() => {
                    Ok(knot_model::editor::ViewDecoration {
                        range,
                        decoration,
                        gutter,
                        virtual_text,
                    })
                }
                _ => Err(DecodeError::Type(
                    "view decorations need a decoration, a gutter mark, or virtual text, and no command",
                )),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            authority,
            items,
            if_revision: reader.integer(4)?,
        })
    }
}

/// Replace the caller's decorations on the captured editor, which only that
/// view paints. They last until replaced, the view closes, or the caller's
/// lifecycle ends.
#[host_operation("editorSetDecorations")]
pub(crate) async fn editor_set_decorations(
    context: HostContext,
    arguments: SetDecorationsArguments,
) -> Result<(), EditorError> {
    use knot_model::buffer::ContributionError;
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        host.set_editor_decorations(owner, editor, &arguments.items, arguments.if_revision, cx)
            .map_err(|error| match error {
                ContributionError::RevisionConflict => EditorError::RevisionConflict,
                ContributionError::Closed | ContributionError::NotFound => {
                    AccessError::InvalidTarget.into()
                }
                ContributionError::InvalidRange => EditorError::InvalidRange,
            })
    })?
}

/// One block of rows, as the package sends it.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockRowsWire {
    line: usize,
    source: u64,
    start: usize,
    end: usize,
    color: Option<String>,
    #[serde(default)]
    highlights: Vec<BlockHighlightWire>,
}

/// A stronger background over a byte range of a block's source.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockHighlightWire {
    range: BlockHighlightRange,
    color: String,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockHighlightRange {
    start_byte_offset: usize,
    end_byte_offset: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetBlocksArguments {
    pub authority: EditorAuthority,
    blocks: Vec<BlockRowsWire>,
}
impl HostArguments for SetBlocksArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let json = reader.text(3, "blocks must be text")?;
        let blocks: Vec<BlockRowsWire> =
            serde_json::from_str(&json).map_err(|_| DecodeError::Type("blocks are invalid"))?;
        if blocks.iter().any(|block| block.start > block.end) {
            return Err(DecodeError::Range(
                "a block's lines must not end before they start",
            ));
        }
        if blocks.iter().any(|block| {
            block
                .highlights
                .iter()
                .any(|mark| mark.range.start_byte_offset > mark.range.end_byte_offset)
        }) {
            return Err(DecodeError::Range(
                "a highlight must not end before it starts",
            ));
        }
        Ok(Self { authority, blocks })
    }
}

/// Replace the caller's block rows on the captured editor: lines of source
/// buffers shown above its lines. Only that view paints them; they last until
/// replaced, the view closes, or the caller's lifecycle ends.
#[host_operation("editorSetBlocks")]
pub(crate) async fn editor_set_blocks(
    context: HostContext,
    arguments: SetBlocksArguments,
) -> Result<(), EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let commands = &host.commands;
        let mut rows = Vec::with_capacity(arguments.blocks.len());
        for block in arguments.blocks {
            let source = host
                .buffers
                .model(
                    &request,
                    BufferHandle::new(block.source),
                    || commands.is_cancelled(request.invocation),
                    cx,
                )
                .map_err(|error| match error {
                    BufferError::BufferClosed => EditorError::BufferClosed,
                    _ => AccessError::Cancelled.into(),
                })?;
            rows.push(crate::app::editor::BlockRows {
                line: block.line,
                source,
                lines: block.start..block.end,
                key: block.color,
                marks: block
                    .highlights
                    .into_iter()
                    .map(|mark| {
                        (
                            mark.range.start_byte_offset..mark.range.end_byte_offset,
                            mark.color,
                        )
                    })
                    .collect(),
            });
        }
        host.set_editor_block_rows(owner, editor, rows, cx);
        Ok(())
    })?
}

/// One run of the annotation lane, as the package sends it.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AnnotationWire {
    start: usize,
    end: usize,
    text: String,
    color: Option<String>,
    background: Option<String>,
    hover: Option<String>,
    command: Option<knot_protocol::ContributionCommand>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetAnnotationsArguments {
    pub authority: EditorAuthority,
    items: Vec<knot_model::editor::Annotation>,
}
impl HostArguments for SetAnnotationsArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let json = reader.text(3, "annotations must be text")?;
        let wire: Vec<AnnotationWire> = serde_json::from_str(&json)
            .map_err(|_| DecodeError::Type("annotations are invalid"))?;
        let mut items: Vec<_> = wire
            .into_iter()
            .map(|item| knot_model::editor::Annotation {
                lines: item.start..item.end,
                text: item.text,
                color: item.color,
                background: item.background,
                hover: item.hover,
                command: item.command,
            })
            .collect();
        if items.iter().any(|item| item.lines.is_empty()) {
            return Err(DecodeError::Range(
                "an annotation's lines must not be empty",
            ));
        }
        items.sort_by_key(|item| item.lines.start);
        if items
            .windows(2)
            .any(|pair| pair[1].lines.start < pair[0].lines.end)
        {
            return Err(DecodeError::Range("annotations must not overlap"));
        }
        Ok(Self { authority, items })
    }
}

/// Replace the caller's annotations on the captured editor: runs of lines
/// its annotation lane labels. They last until replaced, the view closes, or
/// the caller's lifecycle ends.
#[host_operation("editorSetAnnotations")]
pub(crate) async fn editor_set_annotations(
    context: HostContext,
    arguments: SetAnnotationsArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        host.set_editor_annotations(owner, editor, arguments.items, cx);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetCursorStyleArguments {
    pub authority: EditorAuthority,
    pub style: Option<crate::app::editor::CaretShape>,
}
impl HostArguments for SetCursorStyleArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        use crate::app::editor::CaretShape;
        let authority = EditorAuthority::decode(reader, 2)?;
        let style = match reader
            .optional_text(3, "cursor style must be text or null")?
            .as_deref()
        {
            None => None,
            Some("bar") => Some(CaretShape::Bar),
            Some("block") => Some(CaretShape::Block),
            Some("underline") => Some(CaretShape::Underline),
            Some(_) => {
                return Err(DecodeError::Range(
                    "cursor style must be bar, block, or underline",
                ));
            }
        };
        Ok(Self { authority, style })
    }
}

/// Set or clear the caller's caret shape on the captured editor. The shape
/// lasts until cleared, the view closes, or the caller's lifecycle ends.
#[host_operation("editorSetCursorStyle")]
pub(crate) async fn editor_set_cursor_style(
    context: HostContext,
    arguments: SetCursorStyleArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        host.set_editor_caret_shape(owner, editor, arguments.style, cx);
        Ok(())
    })?
}

/// Failures of an editor bar operation.
#[derive(Debug, HostError)]
pub(crate) enum BarError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "BarNotFound", message = "BarNotFound")]
    NotFound,
}
impl From<AccessError> for BarError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

/// What a bar shows, as `openBar` receives it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BarSpecValue {
    #[serde(default)]
    fields: Vec<BarFieldValue>,
    #[serde(default)]
    toggles: Vec<BarToggleValue>,
    #[serde(default)]
    buttons: Vec<BarButtonValue>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BarCommandValue {
    name: String,
    arguments: knot_protocol::CommandArgumentValue,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BarToggleValue {
    id: String,
    icon: knot_protocol::IconRef,
    tooltip: Option<String>,
    active: bool,
    command: BarCommandValue,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BarButtonValue {
    id: String,
    icon: knot_protocol::IconRef,
    tooltip: Option<String>,
    command: BarCommandValue,
}

impl From<BarCommandValue> for knot_model::editor::bars::BarCommand {
    fn from(value: BarCommandValue) -> Self {
        Self {
            name: value.name,
            arguments: value.arguments,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BarFieldValue {
    id: String,
    #[serde(default)]
    placeholder: String,
    #[serde(default)]
    history: Vec<String>,
    #[serde(default)]
    text: String,
}

fn bar_id(reader: &mut dyn ArgumentReader, index: usize) -> Result<String, DecodeError> {
    let id = reader.text(index, "bar id must be text")?;
    if id.is_empty() {
        return Err(DecodeError::Range("bar id must not be empty"));
    }
    Ok(id)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenBarArguments {
    pub authority: EditorAuthority,
    pub id: String,
    pub spec: knot_model::editor::bars::BarSpec,
}
impl HostArguments for OpenBarArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        use knot_model::editor::bars::{BarButton, BarField, BarSpec, BarToggle};
        let authority = EditorAuthority::decode(reader, 2)?;
        let id = bar_id(reader, 3)?;
        let value: BarSpecValue =
            serde_json::from_value(setting_value(reader.command_arguments(4)?))
                .map_err(|_| DecodeError::Type("invalid bar"))?;
        let spec = BarSpec {
            fields: value
                .fields
                .into_iter()
                .map(|field| BarField {
                    id: field.id,
                    placeholder: field.placeholder,
                    history: field.history,
                    text: field.text,
                })
                .collect(),
            toggles: value
                .toggles
                .into_iter()
                .map(|toggle| BarToggle {
                    id: toggle.id,
                    icon: toggle.icon,
                    tooltip: toggle.tooltip,
                    active: toggle.active,
                    command: toggle.command.into(),
                })
                .collect(),
            buttons: value
                .buttons
                .into_iter()
                .map(|button| BarButton {
                    id: button.id,
                    icon: button.icon,
                    tooltip: button.tooltip,
                    command: button.command.into(),
                })
                .collect(),
            message: value.message,
        };
        if let Some(problem) = spec.problem() {
            return Err(DecodeError::Range(problem));
        }
        Ok(Self {
            authority,
            id,
            spec,
        })
    }
}

/// Open the caller's bar on the captured editor, or update it in place. The
/// bar lasts until closed, the view closes, or the caller's lifecycle ends.
#[host_operation("editorOpenBar")]
pub(crate) async fn editor_open_bar(
    context: HostContext,
    arguments: OpenBarArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        host.open_editor_bar(owner, editor, &arguments.id, arguments.spec, cx);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BarArguments {
    pub authority: EditorAuthority,
    pub id: String,
}
impl HostArguments for BarArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            id: bar_id(reader, 3)?,
        })
    }
}

/// Close the caller's bar on the captured editor; closing a bar that is not
/// open does nothing.
#[host_operation("editorCloseBar")]
pub(crate) async fn editor_close_bar(
    context: HostContext,
    arguments: BarArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        editor.update(cx, |editor, cx| editor.close_bar(owner, &arguments.id, cx));
        Ok(())
    })?
}

fn popover_id(reader: &mut dyn ArgumentReader, index: usize) -> Result<String, DecodeError> {
    let id = reader.text(index, "popover id must be text")?;
    if id.is_empty() {
        return Err(DecodeError::Range("popover id must not be empty"));
    }
    Ok(id)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenPopoverArguments {
    pub authority: EditorAuthority,
    pub id: String,
    pub anchor: std::ops::Range<u32>,
    pub options: composites::PopoverOptions,
    pub layout: composites::LayoutWire,
}
impl HostArguments for OpenPopoverArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let line = |value: u64| {
            u32::try_from(value).map_err(|_| DecodeError::Range("popover anchor line is too large"))
        };
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            id: popover_id(reader, 3)?,
            anchor: line(reader.integer(4)?)?..line(reader.integer(5)?)?,
            options: serde_json::from_str(&reader.text(6, "popover options must be text")?)
                .map_err(|_| DecodeError::Type("popover options are invalid"))?,
            layout: decode_composite_layout(
                &reader.text(7, "popover layout must be text")?,
                Surface::Popover,
            )?,
        })
    }
}

/// Open the caller's popover on the captured editor, anchored to a range of
/// its lines, or update it in place. The popover lasts until closed, the
/// anchor is deleted, the view closes, or the caller's lifecycle ends.
#[host_operation("editorOpenPopover")]
pub(crate) async fn editor_open_popover(
    context: HostContext,
    arguments: OpenPopoverArguments,
) -> Result<(), OpenError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let (editor, window) =
            host.contextual_editor_in_window(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let content = host.popover_content(
            owner,
            arguments.anchor,
            arguments.options,
            arguments.layout,
            cx,
        )?;
        host.open_editor_popover(owner, editor, &window, &arguments.id, content, cx);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PopoverArguments {
    pub authority: EditorAuthority,
    pub id: String,
}
impl HostArguments for PopoverArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            id: popover_id(reader, 3)?,
        })
    }
}

/// Close the caller's popover on the captured editor; closing a popover that
/// is not open does nothing.
#[host_operation("editorClosePopover")]
pub(crate) async fn editor_close_popover(
    context: HostContext,
    arguments: PopoverArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        editor.update(cx, |editor, cx| {
            editor.close_popover(owner, &arguments.id, cx)
        });
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditorFocusArguments {
    pub authority: EditorAuthority,
}
impl HostArguments for EditorFocusArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
        })
    }
}

/// Make the captured editor's tab its pane's active tab and focus it.
#[host_operation("editorFocus")]
pub(crate) async fn editor_focus(
    context: HostContext,
    arguments: EditorFocusArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let (editor, window) =
            host.contextual_editor_in_window(&request, arguments.authority, cx)?;
        let window = product::find_window(&window, cx).ok_or(AccessError::InvalidTarget)?;
        window
            .update(cx, |window, cx| window.focus_editor(&editor, cx))
            .then_some(())
            .ok_or(AccessError::InvalidTarget)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FocusBarFieldArguments {
    pub authority: EditorAuthority,
    pub id: String,
    pub field: String,
    pub text: Option<String>,
}
impl HostArguments for FocusBarFieldArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            id: bar_id(reader, 3)?,
            field: reader.text(4, "bar field id must be text")?,
            text: reader.optional_text(5, "bar field text must be text")?,
        })
    }
}

/// Give a field of the caller's bar the captured editor's focus, first
/// replacing its text when one is given.
#[host_operation("editorFocusBarField")]
pub(crate) async fn editor_focus_bar_field(
    context: HostContext,
    arguments: FocusBarFieldArguments,
) -> Result<(), BarError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let field =
            knot_model::editor::bars::BarFieldRef::new(owner, arguments.id, arguments.field);
        let text = arguments.text.map(|text| text.replace(['\r', '\n'], ""));
        editor
            .update(cx, |editor, cx| editor.focus_bar_field(field, text, cx))
            .then_some(())
            .ok_or(BarError::NotFound)
    })?
}

/// Each field's text of one bar, by field ID.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct BarFieldTexts(pub BTreeMap<String, String>);
impl HostSuccess for BarFieldTexts {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// The text of each field of the caller's bar on the captured editor.
#[host_operation("editorBarFields")]
pub(crate) async fn editor_bar_fields(
    context: HostContext,
    arguments: BarArguments,
) -> Result<BarFieldTexts, BarError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        editor
            .read(cx)
            .bar_field_texts(owner, &arguments.id, cx)
            .map(|texts| BarFieldTexts(texts.into_iter().collect()))
            .ok_or(BarError::NotFound)
    })?
}

/// Start field edit notifications for a handle's bars.
#[host_operation("watchEditorBars")]
pub(crate) async fn watch_editor_bars(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.watch_editor_bars(&request, arguments.authority, cx))?
}

/// The bars edited since the last acknowledgment, with their field texts.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct EditedBar {
    pub id: String,
    pub fields: BTreeMap<String, String>,
}
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct EditedBars(pub Vec<EditedBar>);
impl HostSuccess for EditedBars {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A bar notification's listener turn began: returns what was edited since
/// the last one; see `BarWatch`.
#[host_operation("acknowledgeEditorBars")]
pub(crate) async fn acknowledge_editor_bars(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<EditedBars, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        EditedBars(host.acknowledge_editor_bars(owner, arguments.authority, cx))
    })
}

/// Start close notifications for a handle's popovers.
#[host_operation("watchEditorPopovers")]
pub(crate) async fn watch_editor_popovers(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.watch_editor_popovers(&request, arguments.authority, cx))?
}

/// A popover Knot closed, and why.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ClosedPopover {
    pub id: String,
    pub reason: &'static str,
}
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ClosedPopovers(pub Vec<ClosedPopover>);
impl HostSuccess for ClosedPopovers {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A popover notification's listener turn began: returns the popovers closed
/// since the last one; see `PopoverWatch`.
#[host_operation("acknowledgeEditorPopovers")]
pub(crate) async fn acknowledge_editor_popovers(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<ClosedPopovers, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        ClosedPopovers(host.acknowledge_editor_popovers(owner, arguments.authority))
    })
}

fn zone_id(reader: &mut dyn ArgumentReader, index: usize) -> Result<String, DecodeError> {
    let id = reader.text(index, "zone id must be text")?;
    if id.is_empty() {
        return Err(DecodeError::Range("zone id must not be empty"));
    }
    Ok(id)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenZoneArguments {
    pub authority: EditorAuthority,
    pub id: String,
    pub line: u32,
    pub options: composites::ZoneOptions,
    pub layout: composites::LayoutWire,
}
impl HostArguments for OpenZoneArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            id: zone_id(reader, 3)?,
            line: u32::try_from(reader.integer(4)?)
                .map_err(|_| DecodeError::Range("zone line is too large"))?,
            options: serde_json::from_str(&reader.text(5, "zone options must be text")?)
                .map_err(|_| DecodeError::Type("zone options are invalid"))?,
            layout: decode_composite_layout(
                &reader.text(6, "zone layout must be text")?,
                Surface::Popover,
            )?,
        })
    }
}

/// Open the caller's zone on the captured editor, above a line or below the
/// last one, or update it in place. The zone lasts until closed, dismissed,
/// the view closes, or the caller's lifecycle ends.
#[host_operation("editorOpenZone")]
pub(crate) async fn editor_open_zone(
    context: HostContext,
    arguments: OpenZoneArguments,
) -> Result<(), OpenError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let (editor, window) =
            host.contextual_editor_in_window(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let content = host.zone_content(
            owner,
            arguments.line,
            arguments.options,
            arguments.layout,
            cx,
        )?;
        host.open_editor_zone(owner, editor, &window, &arguments.id, content, cx);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ZoneArguments {
    pub authority: EditorAuthority,
    pub id: String,
}
impl HostArguments for ZoneArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            id: zone_id(reader, 3)?,
        })
    }
}

/// Close the caller's zone on the captured editor; closing a zone that is not
/// open does nothing.
#[host_operation("editorCloseZone")]
pub(crate) async fn editor_close_zone(
    context: HostContext,
    arguments: ZoneArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        editor.update(cx, |editor, cx| editor.close_zone(owner, &arguments.id, cx));
        Ok(())
    })?
}

/// Start dismissal notifications for a handle's zones.
#[host_operation("watchEditorZones")]
pub(crate) async fn watch_editor_zones(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.watch_editor_zones(&request, arguments.authority, cx))?
}

/// The IDs of the zones the user dismissed.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ClosedZones(pub Vec<String>);
impl HostSuccess for ClosedZones {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A zone notification's listener turn began: returns the zones dismissed
/// since the last one; see `ZoneWatch`.
#[host_operation("acknowledgeEditorZones")]
pub(crate) async fn acknowledge_editor_zones(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<ClosedZones, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        ClosedZones(host.acknowledge_editor_zones(owner, arguments.authority))
    })
}

/// The first row wholly inside an editor's viewport, the rows that are, and
/// the fractional row and buffer line at its top edge.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub(crate) struct Viewport {
    pub first: usize,
    pub rows: usize,
    pub top: f32,
    pub line: f32,
}

impl Viewport {
    pub(crate) fn of(editor: &crate::app::editor::Editor) -> Self {
        let (first, rows) = editor.viewport();
        Self {
            first,
            rows,
            top: editor.scroll_top(),
            line: editor.scroll_line(),
        }
    }
}
impl HostSuccess for Viewport {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// The rows wholly visible in the captured editor, from its last layout.
#[host_operation("editorViewport")]
pub(crate) async fn editor_viewport(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<Viewport, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        Ok(Viewport::of(editor.read(cx)))
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScrollByArguments {
    pub authority: EditorAuthority,
    pub rows: i64,
}
impl HostArguments for ScrollByArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let knot_protocol::CommandArgumentValue::Number(rows) = reader.command_arguments(3)? else {
            return Err(DecodeError::Type("scroll rows must be a number"));
        };
        Ok(Self {
            authority,
            rows: rows as i64,
        })
    }
}

/// Scroll the captured editor by rows without moving its caret.
#[host_operation("editorScrollBy")]
pub(crate) async fn editor_scroll_by(
    context: HostContext,
    arguments: ScrollByArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        editor.update(cx, |editor, cx| editor.scroll_by_rows(arguments.rows, cx));
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScrollToArguments {
    pub authority: EditorAuthority,
    pub row: f64,
}
impl HostArguments for ScrollToArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let knot_protocol::CommandArgumentValue::Number(row) = reader.command_arguments(3)? else {
            return Err(DecodeError::Type("scroll row must be a number"));
        };
        Ok(Self { authority, row })
    }
}

/// Put a fractional row of the captured editor at the top without moving its
/// caret.
#[host_operation("editorScrollTo")]
pub(crate) async fn editor_scroll_to(
    context: HostContext,
    arguments: ScrollToArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let row = arguments.row as f32;
        editor.update(cx, |editor, cx| editor.scroll_to_row(row, cx));
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScrollToLineArguments {
    pub authority: EditorAuthority,
    pub line: f64,
}
impl HostArguments for ScrollToLineArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let authority = EditorAuthority::decode(reader, 2)?;
        let knot_protocol::CommandArgumentValue::Number(line) = reader.command_arguments(3)? else {
            return Err(DecodeError::Type("scroll line must be a number"));
        };
        Ok(Self { authority, line })
    }
}

/// Put a fractional buffer line of the captured editor at the top without
/// moving its caret.
#[host_operation("editorScrollToLine")]
pub(crate) async fn editor_scroll_to_line(
    context: HostContext,
    arguments: ScrollToLineArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let line = arguments.line as f32;
        editor.update(cx, |editor, cx| editor.scroll_to_line(line, cx));
        Ok(())
    })?
}

/// Start notifications for layouts that change a handle's viewport.
#[host_operation("watchEditorViewport")]
pub(crate) async fn watch_editor_viewport(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.watch_editor_viewport(&request, arguments.authority, cx))?
}

/// The viewport a notification carries; `None` once the handle is gone.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct AcknowledgedViewport(pub Option<Viewport>);
impl HostSuccess for AcknowledgedViewport {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A viewport notification's listener turn began: returns the viewport as of
/// now; see `ViewportWatch`.
#[host_operation("acknowledgeEditorViewport")]
pub(crate) async fn acknowledge_editor_viewport(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<AcknowledgedViewport, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        AcknowledgedViewport(host.acknowledge_editor_viewport(owner, arguments.authority, cx))
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RowAtArguments {
    pub authority: EditorAuthority,
    pub row: u64,
}
impl HostArguments for RowAtArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            row: reader.integer(3)?,
        })
    }
}

/// Where a document row starts: its buffer line and byte column.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub(crate) struct RowStart {
    pub line: usize,
    pub column: usize,
}
impl HostSuccess for RowStart {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// Where a document row of the captured editor starts, the last row's start
/// for a row past the end.
#[host_operation("editorRowAt")]
pub(crate) async fn editor_row_at(
    context: HostContext,
    arguments: RowAtArguments,
) -> Result<RowStart, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let row = usize::try_from(arguments.row).unwrap_or(usize::MAX);
        let (line, column) = editor.read(cx).row_start(row, cx);
        Ok(RowStart { line, column })
    })?
}

/// The document row a byte column of a buffer line shows on in the captured
/// editor.
#[host_operation("editorRowOf")]
pub(crate) async fn editor_row_of(
    context: HostContext,
    arguments: LineMeasureArguments,
) -> Result<u64, EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let line = usize::try_from(arguments.line).map_err(|_| EditorError::InvalidRange)?;
        let column = usize::try_from(arguments.value).map_err(|_| EditorError::InvalidRange)?;
        let row = editor
            .read(cx)
            .row_of_position(line, column, cx)
            .ok_or(EditorError::InvalidRange)?;
        Ok(row as u64)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FoldArguments {
    pub authority: EditorAuthority,
    pub start: u64,
    pub end: u64,
    /// Whether the fold hides all its lines; only `editorFold` reads it.
    pub hidden: bool,
}
impl HostArguments for FoldArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            start: reader.integer(3)?,
            end: reader.integer(4)?,
            hidden: reader
                .optional_boolean(5, "hidden must be a boolean")?
                .unwrap_or(false),
        })
    }
}

/// A fold's first and last buffer lines, and whether it hides them all.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub(crate) struct FoldRange {
    pub start: usize,
    pub end: usize,
    pub hidden: bool,
}

/// The folds of an editor, in the order of `EditorState::fold_list`.
pub(crate) fn fold_ranges(editor: &crate::app::editor::Editor) -> Vec<FoldRange> {
    editor
        .fold_list()
        .into_iter()
        .map(|(lines, hidden)| FoldRange {
            start: lines.start,
            end: lines.end - 1,
            hidden,
        })
        .collect()
}

/// Collapse a range of lines in the captured editor, keeping its first line
/// visible.
#[host_operation("editorFold")]
pub(crate) async fn editor_fold(
    context: HostContext,
    arguments: FoldArguments,
) -> Result<(), EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let folded = editor.update(cx, |editor, cx| {
            editor.fold_through(arguments.start, arguments.end, arguments.hidden, cx)
        });
        folded.then_some(()).ok_or(EditorError::InvalidRange)
    })?
}

/// Expand the collapsed fold over exactly a range of lines of the captured
/// editor, if there is one.
#[host_operation("editorUnfold")]
pub(crate) async fn editor_unfold(
    context: HostContext,
    arguments: FoldArguments,
) -> Result<(), EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        editor.update(cx, |editor, cx| {
            editor.unfold_through(arguments.start, arguments.end, cx)
        });
        Ok(())
    })?
}

/// The collapsed folds of the captured editor, ordered by first line and then
/// outermost first.
#[host_operation("editorFolds")]
pub(crate) async fn editor_folds(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<Vec<FoldRange>, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        Ok(fold_ranges(editor.read(cx)))
    })?
}

/// The regions of the captured editor's text that can fold, as the
/// language's `folds` query or the text's indentation offers them, ordered by
/// first line and then outermost first.
#[host_operation("editorFoldRegions")]
pub(crate) async fn editor_fold_regions(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<Vec<FoldRange>, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        Ok(editor
            .read(cx)
            .fold_regions(cx)
            .iter()
            .map(|lines| FoldRange {
                start: lines.start,
                end: lines.end - 1,
                hidden: false,
            })
            .collect())
    })?
}

/// Start notifications for changes of a handle's folds.
#[host_operation("watchEditorFolds")]
pub(crate) async fn watch_editor_folds(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.watch_editor_folds(&request, arguments.authority, cx))?
}

/// The folds a notification carries; `None` once the handle is gone.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct AcknowledgedFolds(pub Option<Vec<FoldRange>>);
impl HostSuccess for AcknowledgedFolds {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A fold notification's listener turn began: returns the folds as of now;
/// see `FoldWatch`.
#[host_operation("acknowledgeEditorFolds")]
pub(crate) async fn acknowledge_editor_folds(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<AcknowledgedFolds, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        AcknowledgedFolds(host.acknowledge_editor_folds(owner, arguments.authority, cx))
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineMeasureArguments {
    pub authority: EditorAuthority,
    pub line: u64,
    /// A byte column for `editorCellsBefore` and `editorRowOf`, a display
    /// cell for `editorColumnAtCells`.
    pub value: u64,
}
impl HostArguments for LineMeasureArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            authority: EditorAuthority::decode(reader, 2)?,
            line: reader.integer(3)?,
            value: reader.integer(4)?,
        })
    }
}

/// The display cells from the start of a captured editor's buffer line to a
/// byte column in it, with the editor's tab size.
#[host_operation("editorCellsBefore")]
pub(crate) async fn editor_cells_before(
    context: HostContext,
    arguments: LineMeasureArguments,
) -> Result<u64, EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let line = usize::try_from(arguments.line).map_err(|_| EditorError::InvalidRange)?;
        let column = usize::try_from(arguments.value).map_err(|_| EditorError::InvalidRange)?;
        let cells = editor
            .read(cx)
            .line_cells_before(line, column, cx)
            .ok_or(EditorError::InvalidRange)?;
        Ok(cells as u64)
    })?
}

/// The byte column of the character covering a display cell in a captured
/// editor's buffer line, with the editor's tab size.
#[host_operation("editorColumnAtCells")]
pub(crate) async fn editor_column_at_cells(
    context: HostContext,
    arguments: LineMeasureArguments,
) -> Result<u64, EditorError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        let line = usize::try_from(arguments.line).map_err(|_| EditorError::InvalidRange)?;
        let cells = usize::try_from(arguments.value).map_err(|_| EditorError::InvalidRange)?;
        let column = editor
            .read(cx)
            .line_column_at_cells(line, cells, cx)
            .ok_or(EditorError::InvalidRange)?;
        Ok(column as u64)
    })?
}

#[host_operation("editorViewState")]
pub(crate) async fn editor_view_state(
    context: HostContext,
    arguments: EditorArguments,
) -> Result<crate::app::editor::EditorViewState, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        Ok(editor.read(cx).view_state(cx))
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RestoreViewStateArguments {
    pub authority: EditorAuthority,
    pub state: crate::app::editor::EditorViewState,
}
impl HostArguments for RestoreViewStateArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let offset = |reader: &mut dyn ArgumentReader, index| {
            usize::try_from(reader.integer(index)?)
                .map_err(|_| DecodeError::Range("view state offsets must fit in memory"))
        };
        let authority = EditorAuthority::decode(reader, 2)?;
        let anchor = offset(reader, 3)?;
        let caret = offset(reader, 4)?;
        let top = offset(reader, 5)?;
        let knot_protocol::CommandArgumentValue::Number(scroll_x) = reader.command_arguments(6)?
        else {
            return Err(DecodeError::Type("view state scrollX must be a number"));
        };
        Ok(Self {
            authority,
            state: crate::app::editor::EditorViewState {
                anchor,
                caret,
                top,
                scroll_x: scroll_x as f32,
                folds: Vec::new(),
            },
        })
    }
}

/// Restore a captured editor view state. Offsets clamp to the current text.
#[host_operation("editorRestoreViewState")]
pub(crate) async fn editor_restore_view_state(
    context: HostContext,
    arguments: RestoreViewStateArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let editor = host.contextual_editor(&request, arguments.authority, cx)?;
        editor.update(cx, |editor, cx| {
            editor.break_history_group(cx);
            // Extensions restore selection and scroll; folds stay as they are.
            let mut state = arguments.state;
            state.folds = editor.view_state(cx).folds;
            editor.restore_view_state(state, cx);
        });
        Ok(())
    })?
}
