//! Editor handles and their watches, undo groups, input recordings, and
//! the state lifecycles own on editors.

use super::*;

/// A lifecycle's long-lived editor, bound to one exact tab presentation.
pub(super) struct EditorHandle {
    pub(super) owner: ExtensionKey,
    pub(super) view: product::operations::EditorViewHandle,
    pub(super) selection: Option<SelectionWatch>,
    pub(super) bars: Option<BarWatch>,
    pub(super) popovers: Option<PopoverWatch>,
    pub(super) zones: Option<ZoneWatch>,
    pub(super) folds: Option<FoldWatch>,
    pub(super) viewport: Option<ViewportWatch>,
}

/// An undo group a lifecycle holds open on one buffer. `handle` is the
/// editor handle it was opened through; the group ends with that handle.
pub(super) struct UndoGroup {
    pub(super) owner: ExtensionKey,
    pub(super) model: gpui::WeakEntity<crate::app::model::Buffer>,
    /// The view that opened the group, whose selection the step restores.
    pub(super) editor: gpui::WeakEntity<crate::app::editor::Editor>,
    pub(super) handle: Option<u64>,
}

/// An input recording a lifecycle holds open on one editor. `handle` is the
/// editor handle it was started through; the recording ends with that handle.
pub(super) struct InputRecording {
    pub(super) owner: ExtensionKey,
    pub(super) editor: gpui::WeakEntity<crate::app::editor::Editor>,
    pub(super) handle: Option<u64>,
}

/// Follows an editor's selection for one handle. At most one notification is
/// outstanding: `pending` stays set until the listener turn starts and
/// acknowledges it, so changes in between coalesce into that turn.
pub(super) struct SelectionWatch {
    last: (usize, usize),
    pending: bool,
    _observation: Subscription,
}

/// Follows field edits in the bars of a handle's owner on its editor, as
/// `SelectionWatch` follows the selection: `edited` collects the bars edited
/// since the listener turn last acknowledged, and at most one notification
/// is outstanding.
pub(super) struct BarWatch {
    edited: Vec<String>,
    pending: bool,
    _subscription: Subscription,
}

/// Follows the popovers Knot closes in the handle's owner's name on its
/// editor, as `BarWatch` follows bar edits: `closed` collects what closed
/// since the listener turn last acknowledged.
pub(super) struct PopoverWatch {
    closed: Vec<handlers::ClosedPopover>,
    pending: bool,
    _subscription: Subscription,
}

/// Follows the zones the user dismisses in the handle's owner's name on its
/// editor, as `PopoverWatch` follows popovers: `closed` collects the IDs
/// since the listener turn last acknowledged.
pub(super) struct ZoneWatch {
    closed: Vec<String>,
    pending: bool,
    _subscription: Subscription,
}

/// Follows an editor's folds for one handle, as `SelectionWatch` follows the
/// selection.
pub(super) struct FoldWatch {
    last: Vec<handlers::FoldRange>,
    pending: bool,
    _observation: Subscription,
}

/// Follows an editor's viewport for one handle: the view reports a layout
/// that changed it, and at most one notification is outstanding, as for
/// `SelectionWatch`.
pub(super) struct ViewportWatch {
    pending: bool,
    _subscription: Subscription,
}

impl ProductExtensionHost {
    /// The editor an authority names, while its tab presentation is live.
    pub(super) fn contextual_editor(
        &self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &App,
    ) -> Result<Entity<crate::app::editor::Editor>, handlers::AccessError> {
        self.contextual_editor_in_window(request, authority, cx)
            .map(|(editor, _)| editor)
    }

    /// The editor an authority names and the ID of the window showing it.
    pub(super) fn contextual_editor_in_window(
        &self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &App,
    ) -> Result<(Entity<crate::app::editor::Editor>, String), handlers::AccessError> {
        use handlers::{AccessError, EditorAuthority};
        match authority {
            EditorAuthority::Command(authority) => {
                let target = self.context_target(request, Some(authority), cx)?;
                match (target.command_view(cx), target.window.upgrade()) {
                    (Some(crate::app::workbench::CommandView::Editor(view)), Some(window)) => Ok((
                        view.read(cx).editor().clone(),
                        product::window_id(window.entity_id()),
                    )),
                    _ => Err(AccessError::InvalidTarget),
                }
            }
            EditorAuthority::Handle(id) => self
                .editor_handles
                .get(&id)
                .filter(|handle| {
                    handle.owner == ExtensionKey::new(request.extension, request.lifecycle)
                })
                .and_then(|handle| Some((handle.view.editor(cx)?, handle.view.window_id()?)))
                .ok_or(AccessError::InvalidTarget),
        }
    }

    /// Bind a handle for the calling lifecycle to the exact document tab
    /// `target` names; returns its wire authority.
    pub(super) fn open_editor(
        &mut self,
        owner: ExtensionKey,
        target: &knot_protocol::ViewNodeTarget,
        cx: &mut App,
    ) -> Result<u64, handlers::AccessError> {
        let view = product::operations::capture_editor_view(&target.window, &target.view, cx)?;
        self.next_editor_handle += 1;
        let id = self.next_editor_handle;
        self.editor_handles.insert(
            id,
            EditorHandle {
                owner,
                view,
                selection: None,
                bars: None,
                popovers: None,
                zones: None,
                folds: None,
                viewport: None,
            },
        );
        Ok(handlers::EditorAuthority::handle_wire(id))
    }

    /// Start notifying the handle's owner when its editor's selection changes.
    /// Idempotent.
    pub(super) fn watch_editor_selection(
        &mut self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::AccessError> {
        let editor = self.contextual_editor(request, authority, cx)?;
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Err(handlers::AccessError::InvalidTarget);
        };
        let handle = self.editor_handles.get_mut(&id).expect("resolved handle");
        if handle.selection.is_none() {
            let last = editor.read(cx).selection(cx);
            let observation = cx.observe(&editor, move |host, editor, cx| {
                host.editor_selection_observed(id, &editor, cx)
            });
            handle.selection = Some(SelectionWatch {
                last,
                pending: false,
                _observation: observation,
            });
        }
        Ok(())
    }

    pub(super) fn editor_selection_observed(
        &mut self,
        id: u64,
        editor: &Entity<crate::app::editor::Editor>,
        cx: &App,
    ) {
        let current = editor.read(cx).selection(cx);
        let Some(handle) = self.editor_handles.get_mut(&id) else {
            return;
        };
        let Some(watch) = handle.selection.as_mut() else {
            return;
        };
        if watch.last == current {
            return;
        }
        watch.last = current;
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_editor_event(
                handle.owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::SelectionChanged,
            );
        }
    }

    /// A selection notification's listener turn has started: returns the
    /// selection as of now, `None` when the handle is gone, and later changes
    /// queue the next notification.
    pub(super) fn acknowledge_editor_selection(
        &mut self,
        owner: ExtensionKey,
        authority: handlers::EditorAuthority,
        lines: Option<u64>,
        cx: &App,
    ) -> Option<handlers::EditorSelection> {
        let handlers::EditorAuthority::Handle(id) = authority else {
            return None;
        };
        let handle = self
            .editor_handles
            .get_mut(&id)
            .filter(|handle| handle.owner == owner)?;
        handle.selection.as_mut()?.pending = false;
        let editor = handle.view.editor(cx)?;
        Some(handlers::read_selection(&editor, lines, cx))
    }

    /// Start notifying the handle's owner when the user edits a field of one
    /// of its bars on the handle's editor. Idempotent.
    pub(super) fn watch_editor_bars(
        &mut self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::AccessError> {
        let editor = self.contextual_editor(request, authority, cx)?;
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Err(handlers::AccessError::InvalidTarget);
        };
        let handle = self.editor_handles.get_mut(&id).expect("resolved handle");
        if handle.bars.is_none() {
            let subscription = cx.subscribe(
                &editor,
                move |host, _, event: &crate::app::editor::BarFieldEdited, _| {
                    host.editor_bar_edited(id, event)
                },
            );
            handle.bars = Some(BarWatch {
                edited: Vec::new(),
                pending: false,
                _subscription: subscription,
            });
        }
        Ok(())
    }

    pub(super) fn editor_bar_edited(
        &mut self,
        id: u64,
        event: &crate::app::editor::BarFieldEdited,
    ) {
        let Some(handle) = self.editor_handles.get_mut(&id) else {
            return;
        };
        let Some(watch) = handle.bars.as_mut() else {
            return;
        };
        if event.owner != handle.owner {
            return;
        }
        if !watch.edited.contains(&event.bar) {
            watch.edited.push(event.bar.clone());
        }
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_editor_event(
                handle.owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::BarsEdited,
            );
        }
    }

    /// A bar notification's listener turn has started: returns the bars
    /// edited since the last one that are still open, with their field
    /// texts, and later edits queue the next notification.
    pub(super) fn acknowledge_editor_bars(
        &mut self,
        owner: ExtensionKey,
        authority: handlers::EditorAuthority,
        cx: &App,
    ) -> Vec<handlers::EditedBar> {
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Vec::new();
        };
        let Some(handle) = self
            .editor_handles
            .get_mut(&id)
            .filter(|handle| handle.owner == owner)
        else {
            return Vec::new();
        };
        let Some(watch) = handle.bars.as_mut() else {
            return Vec::new();
        };
        watch.pending = false;
        let edited = std::mem::take(&mut watch.edited);
        let Some(editor) = handle.view.editor(cx) else {
            return Vec::new();
        };
        let editor = editor.read(cx);
        edited
            .into_iter()
            .filter_map(|bar| {
                let fields = editor.bar_field_texts(owner, &bar, cx)?;
                Some(handlers::EditedBar {
                    id: bar,
                    fields: fields.into_iter().collect(),
                })
            })
            .collect()
    }

    /// Start notifying the handle's owner when Knot closes one of its
    /// popovers on the handle's editor. Idempotent.
    pub(super) fn watch_editor_popovers(
        &mut self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::AccessError> {
        let editor = self.contextual_editor(request, authority, cx)?;
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Err(handlers::AccessError::InvalidTarget);
        };
        let handle = self.editor_handles.get_mut(&id).expect("resolved handle");
        if handle.popovers.is_none() {
            let subscription = cx.subscribe(
                &editor,
                move |host, _, event: &crate::app::editor::PopoverClosed, _| {
                    host.editor_popover_closed(id, event)
                },
            );
            handle.popovers = Some(PopoverWatch {
                closed: Vec::new(),
                pending: false,
                _subscription: subscription,
            });
        }
        Ok(())
    }

    pub(super) fn editor_popover_closed(
        &mut self,
        id: u64,
        event: &crate::app::editor::PopoverClosed,
    ) {
        let Some(handle) = self.editor_handles.get_mut(&id) else {
            return;
        };
        let Some(watch) = handle.popovers.as_mut() else {
            return;
        };
        if event.owner != handle.owner {
            return;
        }
        watch.closed.push(handlers::ClosedPopover {
            id: event.id.clone(),
            reason: event.reason.name(),
        });
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_editor_event(
                handle.owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::PopoversClosed,
            );
        }
    }

    /// A popover notification's listener turn has started: returns the
    /// popovers closed since the last one, and later closes queue the next
    /// notification.
    pub(super) fn acknowledge_editor_popovers(
        &mut self,
        owner: ExtensionKey,
        authority: handlers::EditorAuthority,
    ) -> Vec<handlers::ClosedPopover> {
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Vec::new();
        };
        let Some(watch) = self
            .editor_handles
            .get_mut(&id)
            .filter(|handle| handle.owner == owner)
            .and_then(|handle| handle.popovers.as_mut())
        else {
            return Vec::new();
        };
        watch.pending = false;
        std::mem::take(&mut watch.closed)
    }

    /// Start notifying the handle's owner when the user dismisses one of its
    /// zones on the handle's editor. Idempotent.
    pub(super) fn watch_editor_zones(
        &mut self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::AccessError> {
        let editor = self.contextual_editor(request, authority, cx)?;
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Err(handlers::AccessError::InvalidTarget);
        };
        let handle = self.editor_handles.get_mut(&id).expect("resolved handle");
        if handle.zones.is_none() {
            let subscription = cx.subscribe(
                &editor,
                move |host, _, event: &crate::app::editor::ZoneClosed, _| {
                    host.editor_zone_closed(id, event)
                },
            );
            handle.zones = Some(ZoneWatch {
                closed: Vec::new(),
                pending: false,
                _subscription: subscription,
            });
        }
        Ok(())
    }

    pub(super) fn editor_zone_closed(&mut self, id: u64, event: &crate::app::editor::ZoneClosed) {
        let Some(handle) = self.editor_handles.get_mut(&id) else {
            return;
        };
        let Some(watch) = handle.zones.as_mut() else {
            return;
        };
        if event.owner != handle.owner {
            return;
        }
        watch.closed.push(event.id.clone());
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_editor_event(
                handle.owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::ZonesClosed,
            );
        }
    }

    /// A zone notification's listener turn has started: returns the zones
    /// dismissed since the last one, and later dismissals queue the next
    /// notification.
    pub(super) fn acknowledge_editor_zones(
        &mut self,
        owner: ExtensionKey,
        authority: handlers::EditorAuthority,
    ) -> Vec<String> {
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Vec::new();
        };
        let Some(watch) = self
            .editor_handles
            .get_mut(&id)
            .filter(|handle| handle.owner == owner)
            .and_then(|handle| handle.zones.as_mut())
        else {
            return Vec::new();
        };
        watch.pending = false;
        std::mem::take(&mut watch.closed)
    }

    /// Start notifying the handle's owner when its editor's folds change.
    /// Idempotent.
    pub(super) fn watch_editor_folds(
        &mut self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::AccessError> {
        let editor = self.contextual_editor(request, authority, cx)?;
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Err(handlers::AccessError::InvalidTarget);
        };
        let handle = self.editor_handles.get_mut(&id).expect("resolved handle");
        if handle.folds.is_none() {
            let last = handlers::fold_ranges(editor.read(cx));
            let observation = cx.observe(&editor, move |host, editor, cx| {
                host.editor_folds_observed(id, &editor, cx)
            });
            handle.folds = Some(FoldWatch {
                last,
                pending: false,
                _observation: observation,
            });
        }
        Ok(())
    }

    pub(super) fn editor_folds_observed(
        &mut self,
        id: u64,
        editor: &Entity<crate::app::editor::Editor>,
        cx: &App,
    ) {
        let current = handlers::fold_ranges(editor.read(cx));
        let Some(handle) = self.editor_handles.get_mut(&id) else {
            return;
        };
        let Some(watch) = handle.folds.as_mut() else {
            return;
        };
        if watch.last == current {
            return;
        }
        watch.last = current;
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_editor_event(
                handle.owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::FoldsChanged,
            );
        }
    }

    /// A fold notification's listener turn has started: returns the folds as
    /// of now, `None` when the handle is gone, and later changes queue the
    /// next notification.
    pub(super) fn acknowledge_editor_folds(
        &mut self,
        owner: ExtensionKey,
        authority: handlers::EditorAuthority,
        cx: &App,
    ) -> Option<Vec<handlers::FoldRange>> {
        let handlers::EditorAuthority::Handle(id) = authority else {
            return None;
        };
        let handle = self
            .editor_handles
            .get_mut(&id)
            .filter(|handle| handle.owner == owner)?;
        handle.folds.as_mut()?.pending = false;
        let editor = handle.view.editor(cx)?;
        Some(handlers::fold_ranges(editor.read(cx)))
    }

    /// Start notifying the handle's owner when a layout changes its editor's
    /// viewport or scroll. Idempotent.
    pub(super) fn watch_editor_viewport(
        &mut self,
        request: &knot_protocol::RequestContext,
        authority: handlers::EditorAuthority,
        cx: &mut Context<Self>,
    ) -> Result<(), handlers::AccessError> {
        let editor = self.contextual_editor(request, authority, cx)?;
        let handlers::EditorAuthority::Handle(id) = authority else {
            return Err(handlers::AccessError::InvalidTarget);
        };
        let handle = self.editor_handles.get_mut(&id).expect("resolved handle");
        if handle.viewport.is_none() {
            let subscription = cx.subscribe(
                &editor,
                move |host, _, _: &crate::app::editor::ViewportChanged, _| {
                    host.editor_viewport_changed(id)
                },
            );
            handle.viewport = Some(ViewportWatch {
                pending: false,
                _subscription: subscription,
            });
        }
        Ok(())
    }

    pub(super) fn editor_viewport_changed(&mut self, id: u64) {
        let Some(handle) = self.editor_handles.get_mut(&id) else {
            return;
        };
        let Some(watch) = handle.viewport.as_mut() else {
            return;
        };
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_editor_event(
                handle.owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::ViewportChanged,
            );
        }
    }

    /// A viewport notification's listener turn has started: returns the
    /// viewport as of now, `None` when the handle is gone, and later changes
    /// queue the next notification.
    pub(super) fn acknowledge_editor_viewport(
        &mut self,
        owner: ExtensionKey,
        authority: handlers::EditorAuthority,
        cx: &App,
    ) -> Option<handlers::Viewport> {
        let handlers::EditorAuthority::Handle(id) = authority else {
            return None;
        };
        let handle = self
            .editor_handles
            .get_mut(&id)
            .filter(|handle| handle.owner == owner)?;
        handle.viewport.as_mut()?.pending = false;
        Some(handlers::Viewport::of(handle.view.editor(cx)?.read(cx)))
    }

    pub(super) fn release_editor(&mut self, owner: ExtensionKey, id: u64, cx: &mut App) {
        if self
            .editor_handles
            .get(&id)
            .is_some_and(|handle| handle.owner == owner)
        {
            self.editor_handles.remove(&id);
            self.end_handle_undo_groups(id, cx);
            self.end_recordings_where(cx, |recording| recording.handle == Some(id));
        }
    }

    /// Start recording the input `editor` receives; the id names it to
    /// [`Self::finish_recording`].
    pub(super) fn begin_recording(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        authority: handlers::EditorAuthority,
        cx: &mut App,
    ) -> u64 {
        self.next_recording += 1;
        let id = self.next_recording;
        editor.update(cx, |editor, _| editor.start_recording(id));
        let handle = match authority {
            handlers::EditorAuthority::Handle(handle) => Some(handle),
            handlers::EditorAuthority::Command(_) => None,
        };
        self.recordings.insert(
            id,
            InputRecording {
                owner,
                editor: editor.downgrade(),
                handle,
            },
        );
        id
    }

    #[cfg(test)]
    pub(crate) fn open_recording_count(&self) -> usize {
        self.recordings.len()
    }

    /// End recording `id` and take what it collected; nothing when it already
    /// ended.
    pub(super) fn finish_recording(
        &mut self,
        owner: ExtensionKey,
        id: u64,
        cx: &mut App,
    ) -> Vec<knot_model::editor::RecordedCommand> {
        if self
            .recordings
            .get(&id)
            .is_none_or(|recording| recording.owner != owner)
        {
            return Vec::new();
        }
        let Some(recording) = self.recordings.remove(&id) else {
            return Vec::new();
        };
        recording
            .editor
            .upgrade()
            .and_then(|editor| editor.update(cx, |editor, _| editor.finish_recording(id)))
            .unwrap_or_default()
    }

    pub(super) fn end_recordings_where(
        &mut self,
        cx: &mut App,
        mut ends: impl FnMut(&InputRecording) -> bool,
    ) {
        let ids = self
            .recordings
            .iter()
            .filter(|(_, recording)| ends(recording))
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in ids {
            if let Some(recording) = self.recordings.remove(&id)
                && let Some(editor) = recording.editor.upgrade()
            {
                editor.update(cx, |editor, _| editor.finish_recording(id));
            }
        }
    }

    /// Open an undo group on the editor's buffer; `None` when the buffer has
    /// one open already.
    pub(super) fn begin_undo_group(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        authority: handlers::EditorAuthority,
        cx: &mut App,
    ) -> Option<u64> {
        let model = editor.read(cx).model().clone();
        let view = editor.read(cx).history_view_state(model.read(cx));
        if !model.update(cx, |model, _| model.begin_undo_group(owner, Some(view))) {
            return None;
        }
        self.next_undo_group += 1;
        let id = self.next_undo_group;
        let handle = match authority {
            handlers::EditorAuthority::Handle(handle) => Some(handle),
            handlers::EditorAuthority::Command(_) => None,
        };
        self.undo_groups.insert(
            id,
            UndoGroup {
                owner,
                model: model.downgrade(),
                editor: editor.downgrade(),
                handle,
            },
        );
        Some(id)
    }

    #[cfg(test)]
    pub(crate) fn open_undo_group_count(&self) -> usize {
        self.undo_groups.len()
    }

    pub(super) fn end_undo_group(&mut self, owner: ExtensionKey, id: u64, cx: &mut App) {
        if self
            .undo_groups
            .get(&id)
            .is_some_and(|group| group.owner == owner)
            && let Some(group) = self.undo_groups.remove(&id)
        {
            Self::finish_undo_group(&group, cx);
        }
    }

    pub(super) fn end_handle_undo_groups(&mut self, handle: u64, cx: &mut App) {
        self.end_undo_groups_where(cx, |group| group.handle == Some(handle));
    }

    pub(super) fn end_undo_groups_where(
        &mut self,
        cx: &mut App,
        mut ends: impl FnMut(&UndoGroup) -> bool,
    ) {
        let ids = self
            .undo_groups
            .iter()
            .filter(|(_, group)| ends(group))
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in ids {
            if let Some(group) = self.undo_groups.remove(&id) {
                Self::finish_undo_group(&group, cx);
            }
        }
    }

    pub(super) fn finish_undo_group(group: &UndoGroup, cx: &mut App) {
        if let Some(model) = group.model.upgrade() {
            let view = group
                .editor
                .upgrade()
                .filter(|editor| editor.read(cx).model() == &model)
                .map(|editor| editor.read(cx).history_view_state(model.read(cx)));
            model.update(cx, |model, _| {
                model.end_undo_group(group.owner, view);
            });
        }
    }

    /// Drop handles whose tab presentation is gone and tell their owners.
    pub(super) fn release_stale_editor_handles(&mut self, cx: &mut App) {
        let stale = self
            .editor_handles
            .iter()
            .filter(|(_, handle)| handle.view.editor(cx).is_none())
            .map(|(id, handle)| (*id, handle.owner))
            .collect::<Vec<_>>();
        for (id, owner) in stale {
            self.editor_handles.remove(&id);
            self.end_handle_undo_groups(id, cx);
            self.end_recordings_where(cx, |recording| recording.handle == Some(id));
            let _ = self.pool.dispatch_editor_event(
                owner,
                handlers::EditorAuthority::handle_wire(id),
                knot_protocol::EditorEvent::Closed,
            );
        }
    }

    /// Set or clear the calling lifecycle's key context on an editor,
    /// remembering the editor so teardown clears it.
    pub(super) fn set_editor_key_context(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        name: &str,
        active: bool,
        cx: &mut App,
    ) {
        editor.update(cx, |editor, _| editor.set_key_context(owner, name, active));
        self.track_owned_editor(owner, &editor);
    }

    /// Open or update the calling lifecycle's bar on an editor, remembering
    /// the editor so teardown closes it.
    pub(super) fn open_editor_bar(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        id: &str,
        spec: knot_model::editor::bars::BarSpec,
        cx: &mut App,
    ) {
        editor.update(cx, |editor, cx| editor.open_bar(owner, id, spec, cx));
        self.track_owned_editor(owner, &editor);
    }

    /// Open or update the calling lifecycle's popover on an editor in the
    /// window `window`, remembering the editor so teardown closes it.
    pub(super) fn open_editor_popover(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        window: &str,
        id: &str,
        content: crate::app::editor::PopoverContentSpec,
        cx: &mut Context<Self>,
    ) {
        let attached = editor.update(cx, |editor, cx| {
            editor.open_popover(owner, id, window, content, cx)
        });
        for view in attached {
            self.attach_hosted_view(window, view, cx);
        }
        self.track_owned_editor(owner, &editor);
    }

    /// Open or update the calling lifecycle's zone on an editor in the window
    /// `window`, remembering the editor so teardown closes it.
    pub(super) fn open_editor_zone(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        window: &str,
        id: &str,
        content: crate::app::editor::ZoneContentSpec,
        cx: &mut Context<Self>,
    ) {
        let attached = editor.update(cx, |editor, cx| {
            editor.open_zone(owner, id, window, content, cx)
        });
        for view in attached {
            self.attach_hosted_view(window, view, cx);
        }
        self.track_owned_editor(owner, &editor);
    }

    /// Attach a view a popover or zone hosts, and route what a tree among
    /// them reports to the host.
    pub(super) fn attach_hosted_view(
        &mut self,
        window: &str,
        view: ExtensionView,
        cx: &mut Context<Self>,
    ) {
        if let ExtensionView::Tree(tree) = &view {
            cx.subscribe(tree, |host, _, event: &TreeViewEvent, cx| {
                if !matches!(
                    event,
                    TreeViewEvent::ContextMenuOpened | TreeViewEvent::ContextMenuClosed
                ) {
                    host.handle_tree_event(event, cx);
                }
            })
            .detach();
        }
        let kind = view.kind(cx);
        self.attach_view(kind, window.to_owned(), view, cx);
    }

    /// Set or clear the calling lifecycle's caret shape on an editor,
    /// remembering the editor so teardown clears it.
    pub(super) fn set_editor_caret_shape(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        shape: Option<crate::app::editor::CaretShape>,
        cx: &mut App,
    ) {
        editor.update(cx, |editor, cx| editor.set_caret_shape(owner, shape, cx));
        self.track_owned_editor(owner, &editor);
    }

    /// Replace the calling lifecycle's decorations on an editor,
    /// remembering the editor so teardown clears them.
    pub(super) fn set_editor_decorations(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        items: &[knot_model::editor::ViewDecoration],
        if_revision: u64,
        cx: &mut App,
    ) -> Result<(), knot_model::buffer::ContributionError> {
        editor.update(cx, |editor, cx| {
            editor.set_decorations(owner, items, if_revision, cx)
        })?;
        self.track_owned_editor(owner, &editor);
        Ok(())
    }

    /// Replace the calling lifecycle's annotations on an editor, remembering
    /// the editor so teardown clears them.
    pub(super) fn set_editor_annotations(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        items: Vec<knot_model::editor::Annotation>,
        cx: &mut App,
    ) {
        editor.update(cx, |editor, cx| editor.set_annotations(owner, items, cx));
        self.track_owned_editor(owner, &editor);
    }

    /// Replace the calling lifecycle's block rows on an editor, remembering
    /// the editor so teardown clears them.
    pub(super) fn set_editor_block_rows(
        &mut self,
        owner: ExtensionKey,
        editor: Entity<crate::app::editor::Editor>,
        rows: Vec<crate::app::editor::BlockRows>,
        cx: &mut App,
    ) {
        editor.update(cx, |editor, cx| editor.set_block_rows(owner, rows, cx));
        self.track_owned_editor(owner, &editor);
    }

    pub(super) fn track_owned_editor(
        &mut self,
        owner: ExtensionKey,
        editor: &Entity<crate::app::editor::Editor>,
    ) {
        let editors = self.owned_editors.entry(owner).or_default();
        editors.retain(|weak| weak.upgrade().is_some());
        if !editors
            .iter()
            .any(|weak| weak.entity_id() == editor.entity_id())
        {
            editors.push(editor.downgrade());
        }
    }
}
