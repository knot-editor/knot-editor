//! The window's jump history, [`JumpHistory`]: what records into it and where
//! Back and Forward go.
//!
//! The window follows the center editor that has focus; when focus moves to
//! another one, the caret the previous one was left at is recorded. An entry
//! anchors that caret in its document's text and becomes a file position when
//! the document closes, so Back reopens the file there.

use super::*;
use crate::app::editor::{CaretJumped, Editor};
use crate::app::model::Buffer;
use crate::app::resource::ResourceUri;
use knot_core::anchored_range::AnchoredRangeId;
use knot_model::buffer::BufferModel;
use knot_model::workbench::jumps::{JumpEntry, JumpHistory};
use knot_protocol::CommandOutcome;

type Entry = JumpEntry<AnchoredRangeId>;

/// Where an entry is, so recording drops an earlier entry at the same place:
/// a line of a file, or of a document without one.
#[derive(Clone, Eq, PartialEq)]
enum Place {
    File(ResourceUri),
    Untitled(DocumentId),
}

type Key = (Place, usize);

/// A window's history and the editor it follows.
#[derive(Default)]
pub(crate) struct WindowJumps {
    history: JumpHistory<Entry>,
    /// The center editor that last had focus.
    current: Option<WeakEntity<Editor>>,
    /// Where a step back or forward is going, whose arrival records nothing.
    arriving: Option<Place>,
    /// Records the jumps `current` announces.
    watch: Option<Subscription>,
}

/// Every window's history, which closing documents convert.
#[derive(Default)]
struct ApplicationJumps(Vec<WeakEntity<WindowJumps>>);

impl Global for ApplicationJumps {}

/// A new window's history.
pub(super) fn window_jumps(cx: &mut App) -> Entity<WindowJumps> {
    let jumps = cx.new(|_| WindowJumps::default());
    let windows = &mut cx.default_global::<ApplicationJumps>().0;
    windows.retain(|jumps| jumps.upgrade().is_some());
    windows.push(jumps.downgrade());
    jumps
}

/// Convert every window's entries in `document`, which is closing, to
/// positions in its file `uri`, or drop them without one.
pub(crate) fn close_document(
    document: DocumentId,
    uri: Option<&ResourceUri>,
    model: &Entity<Buffer>,
    cx: &mut App,
) {
    let Some(windows) = cx.try_global::<ApplicationJumps>() else {
        return;
    };
    let windows: Vec<_> = windows.0.iter().filter_map(WeakEntity::upgrade).collect();
    for jumps in windows {
        jumps.update(cx, |jumps, cx| {
            let buffer = model.read(cx);
            jumps
                .history
                .close_document(document, uri, |anchor| locate(buffer, *anchor));
        });
    }
}

/// The zero-based line and character column of `anchor`.
fn locate(buffer: &BufferModel, anchor: AnchoredRangeId) -> Option<(usize, usize)> {
    let offset = buffer.resolve_view_position(Some(anchor))?.start;
    let line = buffer.line_of_offset(offset);
    let start = buffer.line_range(line).start;
    Some((line, buffer.read(start..offset).chars().count()))
}

fn documents(cx: &App) -> &crate::app::documents::DocumentCollection {
    cx.global::<ApplicationDocuments>().0.read(cx)
}

fn place(document: DocumentId, cx: &App) -> Option<Place> {
    let uri = documents(cx).get(document)?.resource_uri().cloned();
    Some(uri.map_or(Place::Untitled(document), Place::File))
}

/// Where `entry` is now, or `None` once its document or text is gone.
fn key_of(entry: &Entry, cx: &App) -> Option<Key> {
    match entry {
        JumpEntry::Open { document, anchor } => {
            let buffer = documents(cx).get(*document)?.model().read(cx);
            let offset = buffer.resolve_view_position(Some(*anchor))?.start;
            Some((place(*document, cx)?, buffer.line_of_offset(offset)))
        }
        JumpEntry::Closed { uri, line, .. } => Some((Place::File(uri.clone()), *line)),
    }
}

/// Remove the anchors of entries the history no longer holds.
fn release(entries: Vec<Entry>, cx: &mut App) {
    for entry in entries {
        if let JumpEntry::Open { document, anchor } = entry
            && let Some(model) = documents(cx)
                .get(document)
                .map(|document| document.model().clone())
        {
            model.update(cx, |buffer, _| buffer.remove_view_position(Some(anchor)));
        }
    }
}

/// An entry at `offset` of `editor`'s text, anchored there; none outside a
/// document or in an empty text.
fn entry_at(editor: &Entity<Editor>, offset: usize, cx: &mut App) -> Option<(Entry, Key)> {
    let model = editor.read(cx).model().clone();
    let document = documents(cx).document_for_model(&model)?;
    let place = place(document, cx)?;
    // The text may have changed since the caret left `offset`.
    let buffer = model.read(cx);
    if offset > buffer.len() || !buffer.is_char_boundary(offset) {
        return None;
    }
    let anchor = model.update(cx, |buffer, _| buffer.add_view_position(offset..offset))?;
    let line = model.read(cx).line_of_offset(offset);
    Some((JumpEntry::Open { document, anchor }, (place, line)))
}

impl KnotWindow {
    /// The editor of the focused center pane while the workbench has focus.
    pub(super) fn focused_center_editor(&self, cx: &App) -> Option<Entity<Editor>> {
        if self.focus != Focus::Workbench {
            return None;
        }
        let workbench = self.workbench.read(cx);
        let pane = workbench.focused_pane()?;
        if workbench.dock_location(pane.id()).is_some() {
            return None;
        }
        let view = workbench
            .view_node(pane.active_tab(), cx)?
            .focused_leaf()
            .editor
            .clone()?;
        Some(view.read(cx).editor().clone())
    }

    /// Follow focus to another center editor, recording where the previous
    /// one was left unless a step is arriving at its document.
    pub(super) fn follow_center_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.focused_center_editor(cx) else {
            return;
        };
        let jumps = self.jumps.read(cx);
        if jumps
            .current
            .as_ref()
            .is_some_and(|current| current.entity_id() == editor.entity_id())
        {
            return;
        }
        let previous = jumps.current.as_ref().and_then(WeakEntity::upgrade);
        let arriving = jumps.arriving.is_some() && {
            let model = editor.read(cx).model();
            let place = documents(cx)
                .document_for_model(model)
                .and_then(|document| place(document, cx));
            place == jumps.arriving
        };
        self.adopt_center_editor(cx);
        if let Some(previous) = previous.filter(|_| !arriving) {
            let caret = previous.read(cx).selection(cx).1;
            self.record_jump(&previous, caret, cx);
        }
    }

    /// Follow the focused center editor without recording, as after an open
    /// that leaves focus where it was.
    pub(super) fn adopt_center_editor(&mut self, cx: &mut Context<Self>) {
        let editor = self.focused_center_editor(cx);
        let watch = editor.as_ref().map(|editor| {
            cx.subscribe(editor, |this, editor, jump: &CaretJumped, cx| {
                this.record_jump(&editor, jump.from, cx)
            })
        });
        self.jumps.update(cx, |jumps, _| {
            if let Some(editor) = editor {
                jumps.current = Some(editor.downgrade());
                jumps.watch = watch;
            }
            jumps.arriving = None;
        });
    }

    /// Record the caret of the followed editor, before an open that jumps
    /// replaces or leaves it.
    pub(super) fn record_jump_from_current(&mut self, cx: &mut Context<Self>) {
        let current = self
            .jumps
            .read(cx)
            .current
            .as_ref()
            .and_then(WeakEntity::upgrade);
        if let Some(editor) = current {
            let caret = editor.read(cx).selection(cx).1;
            self.record_jump(&editor, caret, cx);
        }
    }

    /// Place the caret of the editor an open presented, as `options` ask,
    /// without announcing a jump: the open recorded it.
    pub(super) fn place_opened(
        &mut self,
        target: &OpenTarget,
        options: &operations::OpenOptions,
        cx: &mut Context<Self>,
    ) {
        if options.position.is_none() && options.selection.is_none() {
            return;
        }
        let Some(captured) = target.tab else {
            return;
        };
        let workbench = self.workbench.read(cx);
        let Some(view) = workbench
            .pane(captured.pane)
            .and_then(|pane| pane.tabs().iter().find(|tab| tab.id() == captured.tab))
            .and_then(|tab| workbench.view_node(tab, cx))
            .and_then(|node| node.focused_leaf().editor.clone())
        else {
            return;
        };
        let editor = view.read(cx).editor().clone();
        let (position, selection) = (options.position, options.selection);
        editor.update(cx, |editor, cx| {
            editor.quietly(cx, |editor, cx| match (selection, position) {
                (Some((anchor, caret, reveal)), _) => {
                    editor.set_selection_checked(anchor, caret, reveal, cx);
                }
                (None, Some((line, column))) => editor.go_to_line_column(line, column, cx),
                (None, None) => {}
            })
        });
    }

    /// Record a jump from `offset` of `editor`'s text.
    fn record_jump(&mut self, editor: &Entity<Editor>, offset: usize, cx: &mut Context<Self>) {
        let Some((entry, key)) = entry_at(editor, offset, cx) else {
            return;
        };
        let removed = self.jumps.update(cx, |jumps, cx| {
            jumps.history.record(entry, key, |entry| key_of(entry, cx))
        });
        release(removed, cx);
    }

    /// Step `count` entries back (negative) or forward from the center
    /// editor, reopening a closed file.
    pub(super) fn step_jumps(
        &mut self,
        count: isize,
        target: &ProductCommandTarget,
        cx: &mut Context<Self>,
    ) -> Result<(), CommandOutcome> {
        let current = self
            .jumps
            .read(cx)
            .current
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .and_then(|editor| {
                let caret = editor.read(cx).selection(cx).1;
                entry_at(&editor, caret, cx)
            });
        let step = self.jumps.update(cx, |jumps, cx| {
            jumps
                .history
                .step(count, current, |entry| key_of(entry, cx))
        });
        release(step.removed, cx);
        let open = OpenTarget::from_command(target);
        match step.target.ok_or(CommandOutcome::Unavailable)? {
            JumpEntry::Open { document, anchor } => {
                let offset = documents(cx)
                    .get(document)
                    .and_then(|document| {
                        document
                            .model()
                            .read(cx)
                            .resolve_view_position(Some(anchor))
                    })
                    .ok_or(CommandOutcome::Unavailable)?
                    .start as u64;
                let place = place(document, cx);
                self.jumps.update(cx, |jumps, _| jumps.arriving = place);
                self.next_open_generation();
                self.present_open_document(document, &open, false, false, cx);
                self.focus_active_surface(cx);
                self.adopt_center_editor(cx);
                let editor = self
                    .focused_center_editor(cx)
                    .ok_or(CommandOutcome::Unavailable)?;
                editor.update(cx, |editor, cx| editor.arrive_at(offset, cx));
                cx.notify();
            }
            JumpEntry::Closed { uri, line, column } => {
                self.jumps.update(cx, |jumps, _| {
                    jumps.arriving = Some(Place::File(uri.clone()))
                });
                // A failure raises its own notice.
                drop(self.start_open_operation_with(
                    OpenRequest::from_uri_for_product(uri),
                    open,
                    operations::OpenOptions {
                        kind: Some(ResourceKind::File),
                        position: Some((line + 1, Some(column + 1))),
                        ..Default::default()
                    },
                    cx,
                ));
            }
        }
        Ok(())
    }
}
