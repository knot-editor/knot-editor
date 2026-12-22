//! Native editors over an authoritative shared buffer model.
//!
//! An [`Editor`] entity owns one [`EditorState`] over a shared [`Buffer`]:
//! it resolves the editor's settings, runs the state's operations against the
//! buffer, carries out the effects they return, and notifies. An
//! [`EditorView`] renders it and handles pointer and platform text input;
//! pointer hit testing uses shaped coordinates.

mod bars;
pub(crate) mod breadcrumbs;
pub(crate) use breadcrumbs::{BreadcrumbClick, TEXT_SIZE as BREADCRUMB_TEXT_SIZE};
mod completion;
mod gap;
mod gutter;
mod input;
mod layout;
pub(crate) mod native_commands;
mod paint;
mod popovers;
mod view;
mod zones;

pub(crate) use bars::BarFieldEdited;
pub(crate) use popovers::{PopoverClosed, PopoverContentSpec};
pub use view::EditorView;
pub(crate) use zones::{ZoneClosed, ZoneContentSpec};

use std::{
    cell::RefCell,
    ops::{Deref, DerefMut, Range},
    sync::Arc,
};

use gutter::GutterLayout;
use layout::*;

use gpui::{prelude::*, *};
use unicode_segmentation::UnicodeSegmentation;

use knot_protocol::{
    ByteRange, ContributionCommand, DecorationStyle, FontFace, GutterStyle, ProviderRegistrationId,
    VirtualTextPlacement,
};

pub(crate) use knot_model::editor::*;

use super::commands::dispatch as commands;

use super::{
    EDITOR_KEY_CONTEXT,
    completion::{
        CompletionProviderRegistration, CompletionRequest, CompletionResponse, CompletionTrigger,
    },
    model::{Buffer, BufferModel, ContributionSource},
    settings::{self, ApplicationSettings, SettingsScope},
    theme::{Highlight, Theme, color, theme},
};

const CARET_BLINK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

/// The caret shows whenever it moves, the text changes, or the view gains
/// focus, then toggles every [`CARET_BLINK_INTERVAL`] while the view stays
/// focused.
#[derive(Default)]
struct CaretBlink {
    /// The caret position, selection, and revision blinking restarted from;
    /// `None` while unfocused.
    key: Option<(usize, usize, bool, u64)>,
    visible: bool,
    _task: Option<Task<()>>,
}

/// Syntax highlights queried for a range of whole lines.
struct SyntaxCache {
    generation: u64,
    range: Range<usize>,
    spans: Vec<(Range<usize>, Highlight)>,
}

impl SyntaxCache {
    fn covers(&self, generation: u64, range: &Range<usize>) -> bool {
        self.generation == generation
            && self.range.start <= range.start
            && range.end <= self.range.end
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct EditorContributionAction {
    pub command: ContributionCommand,
    pub source: ContributionSource,
    pub range: ByteRange,
    pub model: Entity<Buffer>,
    pub window: AnyWindowHandle,
    pub focus: WeakFocusHandle,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EditorRenderingOptions {
    /// Whether the view draws as a text field: inset, in a rounded border
    /// that shows focus.
    pub framed: bool,
}

/// Lines a syntax highlight query covers beyond the requested ones on each
/// side.
const SYNTAX_OVERSCAN: usize = 16;

/// The editor's vertical scroll changed while it laid out, which notifies
/// nobody: a caret move scrolled it into view.
pub(crate) struct Scrolled;

impl EventEmitter<Scrolled> for Editor {}

/// A caret move that history should be able to undo: a move without an edit
/// of more than [`LARGE_MOVE_LINES`] lines, or an explicit jump. `from` is the
/// byte offset the caret left.
pub(crate) struct CaretJumped {
    pub from: usize,
}

impl EventEmitter<CaretJumped> for Editor {}

/// Lines a caret move must exceed to count as a jump.
const LARGE_MOVE_LINES: usize = 10;

/// A layout changed the first row or row count of the editor's viewport.
pub(crate) struct ViewportChanged;

impl EventEmitter<ViewportChanged> for Editor {}

/// The entity of one editor: its [`EditorState`], which it derefs to, over a
/// shared buffer entity. Operations that read the buffer or change the editor
/// take the gpui context; the state's own queries are reached through deref.
pub struct Editor {
    state: EditorState,
    model: Entity<Buffer>,
    /// The in-flight provider requests of the open completion, by its
    /// generation; dropped when the completion closes or moves on.
    completion_tasks: Vec<(u64, ProviderRegistrationId, Task<()>)>,
    /// The document identity and window a completion's provider calls run for.
    completion_origin: Option<(String, String)>,
    /// Counts the text typed into this editor, so a completion scheduled
    /// after typing can tell that more typing followed.
    typing_generation: u64,
    /// Set while a caret move is a jump whatever its distance.
    explicit_jump: bool,
    /// Set while caret moves are not announced as jumps.
    quiet: bool,
    /// The text field behind each field of the open bars.
    bar_inputs: Vec<bars::BarInput>,
    /// The view behind each open popover.
    popover_views: Vec<popovers::PopoverView>,
    /// Where the window should move focus the next time the editor renders.
    content_focus: Option<popovers::ContentFocus>,
    /// The contributed view whose settings scope an editor embedded in a
    /// package's view resolves in; absent for a document's editor.
    settings_view: Option<Arc<str>>,
    /// The view behind each open zone.
    zone_views: Vec<zones::ZoneView>,
    /// The block rows each extension lifecycle set.
    owned_blocks: Vec<OwnedBlocks>,
    _model_subscription: Subscription,
    _release_subscription: Subscription,
}

/// Lines of a source buffer shown above a line of an editor; see
/// [`Editor::set_block_rows`].
#[derive(Clone)]
pub(crate) struct BlockRows {
    /// The line of the editor the rows sit above.
    pub line: usize,
    pub source: Entity<Buffer>,
    /// The source's lines to show, clamped to its line count.
    pub lines: Range<usize>,
    /// The decoration key whose background bands the rows.
    pub key: Option<String>,
    /// Background marks over the source's text: byte ranges of the source,
    /// each with the color key it paints behind the text.
    pub marks: Vec<(Range<usize>, String)>,
}

/// The block rows one lifecycle shows, with the observers that keep them
/// current as their sources change.
struct OwnedBlocks {
    owner: knot_protocol::ExtensionKey,
    rows: Vec<BlockRows>,
    _observers: Vec<Subscription>,
}

/// The block line showing line `line` of `model`, with its syntax highlights
/// and the parts of `marks` (byte ranges of `model`) that fall within it.
pub(crate) fn block_line(
    model: &BufferModel,
    line: usize,
    key: Option<String>,
    marks: &[(Range<usize>, String)],
) -> BlockLine {
    let range = model.line_range(line);
    let text = model.read(range.clone());
    let text = text.trim_end_matches(['\n', '\r']);
    BlockLine {
        highlights: model
            .syntax_highlights(range.start..range.start + text.len())
            .into_iter()
            .map(|(span, highlight)| (span.start - range.start..span.end - range.start, highlight))
            .collect(),
        marks: marks
            .iter()
            .filter_map(|(mark, color)| {
                let start = mark.start.max(range.start) - range.start;
                let end = mark
                    .end
                    .min(range.start + text.len())
                    .checked_sub(range.start)?;
                (start < end && text.is_char_boundary(start) && text.is_char_boundary(end))
                    .then(|| (start..end, color.clone()))
            })
            .collect(),
        text: text.to_owned(),
        key,
    }
}

impl Deref for Editor {
    type Target = EditorState;

    fn deref(&self) -> &EditorState {
        &self.state
    }
}

impl DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut EditorState {
        &mut self.state
    }
}

impl Editor {
    /// Build an editor over `model` whose settings resolve for view `kind`.
    pub(crate) fn new(
        model: Entity<Buffer>,
        kind: impl Into<Arc<str>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind: Arc<str> = kind.into();
        let settings = editor_settings(&kind, model.read(cx), cx);
        let state = model.update(cx, |buffer, _| EditorState::new(kind, settings, buffer));
        let model_subscription = cx.observe(&model, |this, _, cx| {
            let typed_inside = this.typing_in_popover(cx);
            this.update_state(cx, |state, buffer| {
                state.buffer_changed(buffer);
                state.popovers_mut().close_on_edit(buffer, typed_inside);
            });
        });
        let release_subscription = cx.on_release(|this, cx| {
            this.model.update(cx, |buffer, cx| {
                if this.state.release(buffer) {
                    cx.notify();
                }
            });
        });
        Self {
            state,
            model,
            completion_tasks: Vec::new(),
            completion_origin: None,
            typing_generation: 0,
            explicit_jump: false,
            quiet: false,
            bar_inputs: Vec::new(),
            popover_views: Vec::new(),
            content_focus: None,
            settings_view: None,
            zone_views: Vec::new(),
            owned_blocks: Vec::new(),
            _model_subscription: model_subscription,
            _release_subscription: release_subscription,
        }
    }

    /// Replace the state with a fresh one over the same buffer, as a new
    /// editor would start: no selection, scroll, folds, completion, bars,
    /// or decorations survive. Lifecycle key contexts and caret shapes are
    /// kept, so extension presentation stays with the extension state until
    /// the extension resets it. For reusing an editor in tests.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn reset_state(&mut self, cx: &mut Context<Self>) {
        let model = self.model.clone();
        model.update(cx, |buffer, _| {
            self.state.release(buffer);
        });
        let kind: Arc<str> = Arc::from(self.state.view_kind());
        let settings = editor_settings(&kind, model.read(cx), cx);
        let mut state = model.update(cx, |buffer, _| EditorState::new(kind, settings, buffer));
        state.keep_presentation_from(&mut self.state);
        self.state = state;
        self.completion_tasks.clear();
        self.bar_inputs.clear();
        self.popover_views.clear();
        self.zone_views.clear();
        self.content_focus = None;
        cx.notify();
    }

    pub(crate) fn model(&self) -> &Entity<Buffer> {
        &self.model
    }

    /// Run a caret-moving `operation`, announcing [`CaretJumped`] when it
    /// moved the caret without editing, far or as an explicit jump.
    fn update_caret<R>(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&mut EditorState, &mut BufferModel) -> R,
    ) -> R {
        let (revision, from) = (self.model.read(cx).revision(), self.selection(cx).1);
        let result = self.update_state(cx, operation);
        let buffer = self.model.read(cx);
        let to = self.state.selection(buffer).1;
        if !self.quiet && buffer.revision() == revision && to != from {
            let lines = buffer
                .line_of_offset(from)
                .abs_diff(buffer.line_of_offset(to));
            if self.explicit_jump || lines > LARGE_MOVE_LINES {
                cx.emit(CaretJumped { from });
            }
        }
        result
    }

    /// Place the caret at `offset` without announcing a jump, as arriving
    /// through history does.
    pub(crate) fn arrive_at(&mut self, offset: u64, cx: &mut Context<Self>) {
        self.quietly(cx, |editor, cx| {
            editor.set_selection_checked(offset, offset, Reveal::Center, cx);
        });
    }

    /// Run `operation` without announcing the caret moves it makes.
    pub(crate) fn quietly(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        self.quiet = true;
        operation(self, cx);
        self.quiet = false;
    }

    /// Run `operation` with its caret moves announced as jumps, however
    /// short.
    pub(crate) fn jumping<R>(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
    ) -> R {
        self.explicit_jump = true;
        let result = operation(self, cx);
        self.explicit_jump = false;
        result
    }

    /// Run `operation` on the state against the buffer with freshly resolved
    /// settings, then notify the buffer when its text changed, carry out the
    /// queued effects, and notify this editor.
    fn update_state<R>(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&mut EditorState, &mut BufferModel) -> R,
    ) -> R {
        let settings = editor_settings(self.settings_kind(), self.model.read(cx), cx);
        self.state.set_settings(settings);
        let model = self.model.clone();
        let result = model.update(cx, |buffer, cx| {
            let revision = buffer.revision();
            let result = operation(&mut self.state, buffer);
            if buffer.revision() != revision {
                cx.notify();
            }
            result
        });
        self.run_effects(cx);
        self.sync_popover_views(cx);
        self.sync_zone_views(cx);
        self.sync_completion_tasks(cx);
        cx.notify();
        result
    }

    /// Stop the provider calls of completions that ended, and send the
    /// requests the open completion newly owes its providers.
    fn sync_completion_tasks(&mut self, cx: &mut Context<Self>) {
        let generation = self.state.completion_generation();
        self.completion_tasks
            .retain(|(task, _, _)| Some(*task) == generation);
        let requests = self.state.take_completion_requests();
        if let Some((document, window)) = self.completion_origin.clone()
            && !requests.is_empty()
        {
            let editor = cx.entity();
            cx.defer(move |cx| {
                crate::app::extensions::host::send_completion_requests(
                    editor, requests, document, window, cx,
                );
            });
        }
    }

    fn run_effects(&mut self, cx: &mut Context<Self>) {
        for effect in self.state.take_effects() {
            match effect {
                EditorEffect::WriteClipboard(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                EditorEffect::SetDocumentSoftWrap { document, wrap } => {
                    settings::set_document_soft_wrap(document, wrap, cx);
                }
                EditorEffect::SetDocumentRenderWhitespace { document, mode } => {
                    settings::set_document_render_whitespace(document, mode, cx);
                }
                EditorEffect::SetDocumentInsertSpaces { document, spaces } => {
                    settings::set_document_insert_spaces(document, spaces, cx);
                    crate::app::application_observation::changed(cx);
                }
                EditorEffect::DetectIndentation { document } => {
                    settings::reset_document_indentation(document, cx);
                    crate::app::documents::detect_indentation(&self.model, cx);
                    crate::app::application_observation::changed(cx);
                }
            }
        }
    }

    /// Select from `anchor` to `caret` directly, for a test; see
    /// [`EditorState::place_for_test`].
    #[cfg(test)]
    fn place_for_test(
        &mut self,
        anchor: (usize, usize),
        caret: (usize, usize),
        cx: &mut Context<Self>,
    ) {
        self.update_state(cx, |editor, buffer| {
            editor.place_for_test(anchor, caret, buffer)
        });
    }

    #[cfg(test)]
    fn text(&self, cx: &App) -> String {
        self.model.read(cx).text()
    }

    /// The settings scope of this editor's view kind and its buffer's
    /// language and document.
    pub(super) fn settings_scope(&self, model: &BufferModel, cx: &App) -> SettingsScope {
        settings_scope(self.settings_kind(), model, cx)
    }

    /// The view whose settings this editor follows: the contributed view
    /// that holds it, else its own kind.
    fn settings_kind(&self) -> &str {
        self.settings_view
            .as_deref()
            .unwrap_or_else(|| self.state.view_kind())
    }

    /// Resolve settings in the scope of the contributed view `view` that
    /// holds this editor.
    pub(crate) fn set_settings_view(&mut self, view: Option<String>, cx: &mut Context<Self>) {
        let view = view.map(Arc::<str>::from);
        if self.settings_view != view {
            self.settings_view = view;
            cx.notify();
        }
    }

    /// Whether the editor shows a gutter: always for a document's, and as
    /// `editor.gutter` says for one a package embeds in its view.
    pub(crate) fn shows_gutter(&self, cx: &App) -> bool {
        self.settings_view.is_none()
            || settings::editor_gutter(&self.settings_scope(self.model.read(cx), cx), cx)
    }

    /// Columns per tab stop for this editor's view kind and its buffer's
    /// language.
    pub(crate) fn tab_size(&self, model: &BufferModel, cx: &App) -> usize {
        settings::editor_tab_size(&self.settings_scope(model, cx), cx)
    }

    #[cfg(test)]
    pub(crate) fn selected_byte_range(&self, cx: &App) -> Option<Range<usize>> {
        self.state.selected_byte_range(self.model.read(cx))
    }

    /// The restorable presentation state: selection ends and the top visible
    /// row as byte offsets, and horizontal scroll in pixels.
    pub(crate) fn view_state(&self, cx: &App) -> EditorViewState {
        self.state.view_state(self.model.read(cx))
    }

    /// Apply a restored presentation state; see
    /// [`EditorState::restore_view_state`].
    pub(crate) fn restore_view_state(&mut self, state: EditorViewState, cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| {
            editor.restore_view_state(state, buffer)
        });
    }

    /// The selection's anchor and caret as byte offsets; equal without a
    /// selection.
    pub(crate) fn selection(&self, cx: &App) -> (usize, usize) {
        self.state.selection(self.model.read(cx))
    }

    /// Set `owner`'s caret shape, or clear it with `None` to reveal the
    /// previous lifecycle's.
    pub(crate) fn set_caret_shape(
        &mut self,
        owner: knot_protocol::ExtensionKey,
        shape: Option<CaretShape>,
        cx: &mut Context<Self>,
    ) {
        self.state.set_caret_shape(owner, shape);
        cx.notify();
    }

    /// The command a text binding routes this editor's typed text to.
    pub(crate) fn text_command(
        &self,
        available: &dyn Fn(&knot_protocol::CommandName) -> bool,
        cx: &App,
    ) -> Option<knot_protocol::CommandName> {
        cx.try_global::<crate::app::commands::keymaps::ApplicationKeymaps>()?
            .0
            .resolve_text(
                self.state.view_kind(),
                &self.live_key_contexts(cx),
                available,
            )
    }

    /// The keymap view kind and live key contexts of this editor.
    pub(crate) fn key_scope(&self, cx: &App) -> (String, Vec<String>) {
        (
            self.state.view_kind().to_owned(),
            self.live_key_contexts(cx)
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )
    }

    /// The key contexts keys resolve against: the state's, and
    /// [`LINE_ACTION_KEY_CONTEXT`] while the caret's line has a line action.
    pub(crate) fn live_key_contexts(&self, cx: &App) -> Vec<&str> {
        let mut contexts = self.state.key_contexts();
        if self.line_action(cx).is_some() {
            contexts.push(knot_model::editor::LINE_ACTION_KEY_CONTEXT);
        }
        contexts
    }

    /// The command of the caret's line, if the buffer gives it one.
    pub(crate) fn line_action(&self, cx: &App) -> Option<knot_protocol::ContributionCommand> {
        self.model
            .read(cx)
            .line_action(self.state.caret().0)
            .cloned()
    }

    /// Clear every key context, caret shape, bar, and decoration `owner` set.
    pub(crate) fn remove_owner_state(
        &mut self,
        owner: knot_protocol::ExtensionKey,
        cx: &mut Context<Self>,
    ) {
        let model = self.model.clone();
        model.update(cx, |buffer, _| self.state.remove_owner_state(owner, buffer));
        self.sync_bar_inputs(cx);
        self.sync_popover_views(cx);
        self.sync_zone_views(cx);
        if self.owned_blocks.iter().any(|blocks| blocks.owner == owner) {
            self.set_block_rows(owner, Vec::new(), cx);
        }
        cx.notify();
    }

    /// Replace `owner`'s decorations on this view at buffer revision
    /// `if_revision`.
    pub(crate) fn set_decorations(
        &mut self,
        owner: knot_protocol::ExtensionKey,
        items: &[knot_model::editor::ViewDecoration],
        if_revision: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), knot_model::buffer::ContributionError> {
        let model = self.model.clone();
        model.update(cx, |buffer, _| {
            self.state
                .set_decorations(owner, items, if_revision, buffer)
        })?;
        cx.notify();
        Ok(())
    }

    /// Replace `owner`'s annotations on this view.
    pub(crate) fn set_annotations(
        &mut self,
        owner: knot_protocol::ExtensionKey,
        items: Vec<knot_model::editor::Annotation>,
        cx: &mut Context<Self>,
    ) {
        let model = self.model.clone();
        model.update(cx, |buffer, _| {
            self.state.set_annotations(owner, items, buffer)
        });
        cx.notify();
    }

    /// Move the selection to byte offsets on character boundaries within the
    /// text. Like other caret moves, this ends the current typing undo group.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_selection(
        &mut self,
        anchor: usize,
        caret: usize,
        reveal: Reveal,
        cx: &mut Context<Self>,
    ) {
        self.update_caret(cx, |editor, buffer| {
            editor.set_selection(anchor, caret, reveal, buffer)
        });
    }

    /// Place the caret at a 1-based line and optional column, revealed
    /// centered; see [`EditorState::set_caret_at_line_column`].
    pub(crate) fn go_to_line_column(
        &mut self,
        line: usize,
        column: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.update_caret(cx, |editor, buffer| {
            editor.set_caret_at_line_column(line, column, Reveal::Center, buffer)
        });
    }

    /// Move the selection to extension-named offsets; see
    /// [`EditorState::set_selection_checked`].
    pub(crate) fn set_selection_checked(
        &mut self,
        anchor: u64,
        caret: u64,
        reveal: Reveal,
        cx: &mut Context<Self>,
    ) -> bool {
        self.update_caret(cx, |editor, buffer| {
            editor.set_selection_checked(anchor, caret, reveal, buffer)
        })
    }

    /// Select from `anchor` to `caret`, a caret alone when they are equal,
    /// as a click or drag does.
    pub(super) fn select_from(
        &mut self,
        anchor: (usize, usize),
        caret: (usize, usize),
        cx: &mut Context<Self>,
    ) {
        self.update_caret(cx, |editor, buffer| {
            editor.select_from(anchor, caret, buffer)
        });
    }

    /// Place the caret for a context menu opened at `at`; see
    /// [`EditorState::place_for_context_menu`].
    pub(super) fn place_for_context_menu(&mut self, at: (usize, usize), cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| {
            editor.place_for_context_menu(at, buffer)
        });
    }

    /// The buffer line the document row `row` belongs to and the byte column
    /// where the row starts in it; a row past the last is the last.
    pub(crate) fn row_start(&self, row: usize, cx: &App) -> (usize, usize) {
        self.state.row_start(row, self.model.read(cx))
    }

    /// The document row showing byte `column` of `line`; see
    /// [`EditorState::row_of_position`].
    pub(crate) fn row_of_position(&self, line: usize, column: usize, cx: &App) -> Option<usize> {
        self.state
            .row_of_position(line, column, self.model.read(cx))
    }

    /// Scroll by `rows`, negative upward, without moving the caret or
    /// revealing it; the scroll stays within the text.
    pub(crate) fn scroll_by_rows(&mut self, rows: i64, cx: &mut Context<Self>) {
        self.state.scroll_by_rows(rows);
        cx.notify();
    }

    /// Put document row `row`, which may be fractional, at the top without
    /// moving the caret; the scroll stays within the text.
    pub(crate) fn scroll_to_row(&mut self, row: f32, cx: &mut Context<Self>) {
        self.state.scroll_to_row(row);
        cx.notify();
    }

    /// Scroll a fractional buffer line to the top; see
    /// [`EditorState::scroll_to_line`].
    pub(crate) fn scroll_to_line(&mut self, line: f32, cx: &mut Context<Self>) {
        self.state.scroll_to_line(line);
        cx.notify();
    }

    /// Scroll by `rows`, which may be fractional, and `x` pixels sideways
    /// within `max_x`, without moving the caret, as the wheel does.
    pub(super) fn scroll_by(&mut self, rows: f32, x: f32, max_x: f32, cx: &mut Context<Self>) {
        self.state.scroll_by(rows, x, max_x);
        cx.notify();
    }

    pub(crate) fn break_history_group(&self, cx: &mut App) {
        self.model
            .update(cx, |model, _| model.break_history_group());
    }

    /// Run the native editing or movement command `command`; `false` when
    /// it is not one or does not apply. Paste reads the clipboard.
    pub(crate) fn execute_editing_command(
        &mut self,
        command: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if command == commands::PASTE_COMMAND {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            self.update_state(cx, |editor, buffer| editor.paste(text.as_deref(), buffer));
            return true;
        }
        self.explicit_jump = matches!(
            command,
            commands::MOVE_DOCUMENT_START_COMMAND
                | commands::MOVE_DOCUMENT_END_COMMAND
                | commands::SELECT_DOCUMENT_START_COMMAND
                | commands::SELECT_DOCUMENT_END_COMMAND
                | commands::JUMP_TO_MATCHING_BRACKET_COMMAND
        );
        let executed = self.update_caret(cx, |editor, buffer| {
            editor.execute_editing_command(command, buffer)
        });
        self.explicit_jump = false;
        executed
    }

    /// The request for pasting `text` over `range`, default the selection;
    /// see [`EditorState::paste_request`].
    pub(crate) fn paste_request(
        &self,
        text: &str,
        range: Option<std::ops::Range<usize>>,
        cx: &App,
    ) -> Option<knot_model::editor::PasteRequest> {
        self.state.paste_request(text, range, self.model.read(cx))
    }

    /// Paste the answer to `request`; see [`EditorState::paste_answered`].
    pub(crate) fn paste_answered(
        &mut self,
        request: &knot_model::editor::PasteRequest,
        answer: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.update_state(cx, |editor, buffer| {
            editor.paste_answered(request, answer, buffer)
        });
    }

    /// Note that text was typed, and return the count to revalidate a
    /// completion scheduled after it.
    pub(crate) fn note_typing(&mut self) -> u64 {
        self.typing_generation += 1;
        self.typing_generation
    }

    pub(crate) fn typing_generation(&self) -> u64 {
        self.typing_generation
    }

    /// What completion the typing of `text` calls for; see
    /// [`EditorState::completion_after_typing`].
    pub(crate) fn completion_after_typing(
        &self,
        text: &str,
        providers: &[CompletionProviderRegistration],
        cx: &App,
    ) -> knot_model::editor::TypedCompletion {
        self.state
            .completion_after_typing(text, providers, self.model.read(cx))
    }

    /// Whether typing a word may open a completion now.
    pub(crate) fn completion_is_due(&self, cx: &App) -> bool {
        self.state.completion_is_due(self.model.read(cx))
    }

    /// Open a completion at the caret; returns the requests to send its
    /// providers.
    pub(crate) fn start_completion(
        &mut self,
        providers: Vec<CompletionProviderRegistration>,
        trigger: CompletionTrigger,
        origin: (String, String),
        cx: &mut Context<Self>,
    ) -> Vec<(CompletionProviderRegistration, CompletionRequest)> {
        self.completion_origin = Some(origin);
        self.update_state(cx, |editor, buffer| {
            editor.start_completion(providers, trigger, buffer)
        })
    }

    pub(crate) fn apply_completion_response(
        &mut self,
        response: CompletionResponse,
        cx: &mut Context<Self>,
    ) -> bool {
        let applied = self
            .state
            .apply_completion_response(response, self.model.read(cx));
        if applied {
            self.sync_completion_tasks(cx);
            cx.notify();
        }
        applied
    }

    /// Cancel `registration`'s unanswered request, so its signal aborts
    /// before the provider is asked again.
    pub(crate) fn cancel_completion_request(&mut self, registration: ProviderRegistrationId) {
        self.completion_tasks
            .retain(|(_, provider, _)| *provider != registration);
    }

    /// Keep `task`, a provider request of the completion of `generation`,
    /// while that completion stays open.
    pub(crate) fn retain_completion_task(
        &mut self,
        generation: u64,
        registration: ProviderRegistrationId,
        task: Task<()>,
    ) {
        if self.state.completion_generation() == Some(generation) {
            self.completion_tasks.push((generation, registration, task));
        }
    }

    pub(crate) fn cancel_completion_provider(
        &mut self,
        registration: ProviderRegistrationId,
        cx: &mut Context<Self>,
    ) {
        self.completion_tasks
            .retain(|(_, provider, _)| *provider != registration);
        self.state.cancel_completion_provider(registration);
        cx.notify();
    }

    /// Run the completion list command `command`; false when no list shows.
    pub(crate) fn execute_completion_command(
        &mut self,
        command: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.state.completion_surface().is_none() {
            return false;
        }
        match command {
            commands::COMPLETION_NEXT_COMMAND => {
                self.state.move_completion_selection(1);
            }
            commands::COMPLETION_PREVIOUS_COMMAND => {
                self.state.move_completion_selection(-1);
            }
            commands::COMPLETION_ACCEPT_COMMAND => self.accept_selected_completion(false, cx),
            commands::COMPLETION_ACCEPT_REPLACE_COMMAND => {
                self.accept_selected_completion(true, cx)
            }
            commands::COMPLETION_DISMISS_COMMAND => self.state.reject_completion(),
            _ => return false,
        }
        self.sync_completion_tasks(cx);
        cx.notify();
        true
    }

    /// Accept item `id` of the completion list, as a click does.
    pub(crate) fn accept_completion_item(
        &mut self,
        id: knot_model::completion::CompletionItemId,
        cx: &mut Context<Self>,
    ) {
        self.state.select_completion_item(id);
        self.accept_selected_completion(false, cx);
    }

    /// Accept the selected completion, recording the input that replays it.
    fn accept_selected_completion(&mut self, replace_suffix: bool, cx: &mut Context<Self>) {
        let accepted = self.update_state(cx, |editor, buffer| {
            editor.accept_selected_completion(replace_suffix, buffer)
        });
        for entry in accepted.into_iter().flatten() {
            self.state.record_input(entry);
        }
    }

    /// Collapse the lines `lines`; see [`EditorState::fold`].
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn fold(&mut self, lines: Range<usize>, cx: &mut Context<Self>) -> bool {
        self.update_state(cx, |editor, buffer| editor.fold(lines, buffer))
    }

    /// Show again the lines of the hidden fold over `lines` that `reveal`
    /// names, as many from an end as `editor.foldRevealLines` says.
    pub(crate) fn reveal_fold(
        &mut self,
        lines: &Range<usize>,
        reveal: FoldReveal,
        cx: &mut Context<Self>,
    ) {
        let count = self.fold_reveal_lines(cx);
        self.update_state(cx, |editor, buffer| {
            editor.reveal_fold(lines, reveal, count, buffer)
        });
    }

    /// How many lines a reveal button of a hidden fold shows.
    pub(crate) fn fold_reveal_lines(&self, cx: &App) -> usize {
        settings::editor_fold_reveal_lines(&self.settings_scope(self.model.read(cx), cx), cx)
    }

    /// Expand the collapsed fold over exactly `lines`, if there is one.
    pub(crate) fn unfold(&mut self, lines: &Range<usize>, cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| editor.unfold(lines, buffer));
    }

    /// Collapse the lines `start` through `last` inclusive; see
    /// [`EditorState::fold_through`].
    pub(crate) fn fold_through(
        &mut self,
        start: u64,
        last: u64,
        hidden: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.update_state(cx, |editor, buffer| {
            editor.fold_through(start, last, hidden, buffer)
        })
    }

    /// Expand the fold over the lines `start` through `last` inclusive.
    pub(crate) fn unfold_through(&mut self, start: u64, last: u64, cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| {
            editor.unfold_through(start, last, buffer)
        });
    }

    /// The folds as line ranges with whether each is hidden; see
    /// [`EditorState::fold_list`].
    pub(crate) fn fold_list(&self) -> Vec<(Range<usize>, bool)> {
        self.state.fold_list()
    }

    /// The regions the language's `folds` query or, without one, the text's
    /// indentation offers, as line ranges ordered by first line.
    pub(crate) fn fold_regions(&self, cx: &App) -> Arc<[Range<usize>]> {
        self.model.read(cx).fold_regions()
    }

    /// The foldable lines among `lines` that are not hidden, each with whether
    /// it starts a collapsed fold.
    pub(super) fn fold_marks(&self, lines: Range<usize>, cx: &App) -> Vec<(usize, bool)> {
        self.state.fold_marks(lines, self.model.read(cx))
    }

    pub(super) fn toggle_fold_at_line(
        &mut self,
        line: usize,
        recursive: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_state(cx, |editor, buffer| {
            editor.toggle_fold_at_line(line, recursive, buffer)
        });
    }

    /// Select whole lines from a click on the line numbers; returns what a
    /// drag then extends from.
    pub(super) fn select_lines_from_gutter(
        &mut self,
        line: usize,
        extend: bool,
        cx: &mut Context<Self>,
    ) -> DragAnchor {
        self.update_state(cx, |editor, buffer| {
            editor.select_lines_from_gutter(line, extend, buffer)
        })
    }

    /// Insert typed or committed `text`; see [`EditorState::type_text`].
    pub(crate) fn type_text(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        self.update_state(cx, |editor, buffer| editor.type_text(range, text, buffer));
    }

    /// Insert `text` the keyboard or an input method committed, recording it
    /// as typed input.
    pub(crate) fn type_input(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        self.state.record_input(RecordedCommand::typed(text, 0));
        self.type_text(range, text, cx);
    }

    /// Type `text` over the `replace` characters before the caret, as the
    /// `editor.type` command does; see [`EditorState::type_text_replacing`].
    pub(crate) fn type_replacing(&mut self, replace: usize, text: &str, cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| {
            editor.type_text_replacing(replace, text, buffer)
        });
    }

    /// Append a command a key ran to the input recordings.
    pub(crate) fn record_command(&mut self, command: &knot_protocol::Command) {
        if self.state.is_recording() {
            self.state.record_input(RecordedCommand {
                command: command.name.to_string(),
                arguments: command.arguments.clone(),
            });
        }
    }

    pub(crate) fn start_recording(&mut self, id: u64) {
        self.state.start_recording(id);
    }

    pub(crate) fn finish_recording(&mut self, id: u64) -> Option<Vec<RecordedCommand>> {
        self.state.finish_recording(id)
    }

    /// Mark composing `new_text`; see [`EditorState::mark_text`]. Text a
    /// binding claims never reaches the buffer, so neither does its
    /// composition; the commit arrives as ordinary text.
    pub(super) fn mark_text(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        // Composition is suppressed wherever a text binding exists, whether
        // or not its command is available when the text commits.
        if self.text_command(&|_| true, cx).is_some() {
            return;
        }
        self.update_state(cx, |editor, buffer| {
            editor.mark_text(range, new_text, new_selected_range, buffer)
        });
    }

    /// Commit the preedit marking without changing its text or selection.
    pub(super) fn unmark_text(&mut self, cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| editor.unmark_text(buffer));
    }

    /// The selection as document-wide UTF-16 offsets.
    fn selected_utf16(&self, cx: &App) -> UTF16Selection {
        let (range, reversed) = self.state.selected_utf16(self.model.read(cx));
        UTF16Selection { range, reversed }
    }

    /// Clean the text up for a save as the settings of this editor's document
    /// ask; see [`EditorState::clean_up_for_save`].
    pub(crate) fn clean_up_for_save(&mut self, cx: &mut Context<Self>) {
        self.update_state(cx, |editor, buffer| editor.clean_up_for_save(buffer));
    }

    /// Wrap lines to `wrap`, or stop wrapping with `None`.
    pub(super) fn set_wrap(&mut self, wrap: Option<WrapWidth>, cx: &App) {
        self.state.set_wrap(wrap, self.model.read(cx));
    }

    /// Replace `owner`'s block rows with `rows`, each showing lines of a
    /// source buffer above a line of this editor. They repaint when a source's
    /// text or syntax changes, and a source that ends leaves its last lines.
    pub(crate) fn set_block_rows(
        &mut self,
        owner: knot_protocol::ExtensionKey,
        rows: Vec<BlockRows>,
        cx: &mut Context<Self>,
    ) {
        self.owned_blocks.retain(|blocks| blocks.owner != owner);
        if !rows.is_empty() {
            let mut sources: Vec<Entity<Buffer>> = Vec::new();
            for row in &rows {
                if !sources.contains(&row.source) {
                    sources.push(row.source.clone());
                }
            }
            let observers = sources
                .iter()
                .map(|source| cx.observe(source, |this, _, cx| this.show_blocks(cx)))
                .collect();
            self.owned_blocks.push(OwnedBlocks {
                owner,
                rows,
                _observers: observers,
            });
        }
        self.show_blocks(cx);
    }

    /// Show every lifecycle's block rows, read
    /// from their sources as they are now.
    fn show_blocks(&mut self, cx: &mut Context<Self>) {
        let mut blocks = Vec::new();
        for owned in &self.owned_blocks {
            for row in &owned.rows {
                let source = row.source.read(cx);
                let end = row.lines.end.min(source.line_count());
                let lines = (row.lines.start..end)
                    .map(|line| block_line(source, line, row.key.clone(), &row.marks))
                    .collect();
                blocks.push(Block {
                    line: row.line,
                    lines,
                });
            }
        }
        self.state.set_blocks(blocks, self.model.read(cx));
        cx.notify();
    }

    /// Lay out as a view `rows` rows tall and `columns` cells wide would,
    /// wrapping when `editor.softWrap` is on, for a test without a window.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn lay_out_for_test(&mut self, rows: f32, columns: usize, cx: &App) {
        let settings = editor_settings(self.settings_kind(), self.model.read(cx), cx);
        self.state.set_settings(settings);
        self.state
            .lay_out_for_test(rows, columns, self.model.read(cx));
    }

    /// The display cells from the start of buffer line `line` to byte `column`
    /// in it, with tabs expanded; see [`EditorState::line_cells_before`].
    pub(crate) fn line_cells_before(&self, line: usize, column: usize, cx: &App) -> Option<usize> {
        let model = self.model.read(cx);
        EditorState::line_cells_before(line, column, self.tab_size(model, cx), model)
    }

    /// The byte column at display cell `cells` of `line`; see
    /// [`EditorState::line_column_at_cells`].
    pub(crate) fn line_column_at_cells(
        &self,
        line: usize,
        cells: usize,
        cx: &App,
    ) -> Option<usize> {
        let model = self.model.read(cx);
        EditorState::line_column_at_cells(line, cells, self.tab_size(model, cx), model)
    }

    /// The brackets highlighted at the caret.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn matched_brackets_for_test(&self, cx: &App) -> Option<[Range<usize>; 2]> {
        self.state.matched_brackets(self.model.read(cx))
    }
}

/// Clean `model`'s text up for a save with no editor showing it: every line is
/// trimmed, as the document's settings ask.
pub(crate) fn clean_up_model_for_save(model: &Entity<Buffer>, cx: &mut App) {
    let settings = editor_settings("editor", model.read(cx), cx);
    model.update(cx, |buffer, cx| {
        let revision = buffer.revision();
        let mut editor = EditorState::new("editor", settings, buffer);
        editor.clean_up_all_for_save(buffer);
        editor.release(buffer);
        if buffer.revision() != revision {
            cx.notify();
        }
    });
}

/// The settings scope of an editor of view `kind` over `model`.
fn settings_scope(kind: &str, model: &BufferModel, cx: &App) -> SettingsScope {
    SettingsScope {
        language: Some(crate::app::languages::effective_language(model)),
        view: Some(kind.to_string()),
        document: model.document().map(|document| document.to_string()),
        path: model
            .document()
            .and_then(|document| settings::document_path(document, cx)),
        resource: model
            .document()
            .and_then(|document| settings::document_resource(document, cx)),
    }
}

/// The settings an editor of view `kind` over `model` follows.
fn editor_settings(kind: &str, model: &BufferModel, cx: &App) -> EditorSettings {
    let scope = settings_scope(kind, model, cx);
    EditorSettings {
        tab_size: settings::editor_tab_size(&scope, cx),
        indent_size: settings::editor_indent_size(&scope, cx),
        insert_spaces: settings::editor_insert_spaces(&scope, cx),
        auto_closing_brackets: settings::editor_auto_closing_brackets(&scope, cx),
        auto_surround: settings::editor_auto_surround(&scope, cx),
        soft_wrap: settings::editor_soft_wrap(&scope, cx),
        render_whitespace: settings::editor_render_whitespace(&scope, cx),
        scroll_beyond_last_line: settings::editor_scroll_beyond_last_line(&scope, cx),
        trim_trailing_whitespace: settings::files_trim_trailing_whitespace(&scope, cx),
        insert_final_newline: settings::files_insert_final_newline(&scope, cx),
        completion_styles: knot_model::matching::styles_from_names(&settings::strings(
            settings::COMPLETION_STYLES,
            cx,
        )),
        completion_auto: settings::boolean(settings::COMPLETION_AUTO, cx),
        completion_delay_ms: settings::integer(settings::COMPLETION_DELAY, cx).max(0) as u64,
    }
}

#[cfg(test)]
mod tests;
