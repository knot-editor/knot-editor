//! Completion sessions for one editor: opening one over the word at the
//! caret, following edits inside that word, and accepting an item.

use unicode_segmentation::UnicodeSegmentation;

use super::*;

/// The word around byte offset `caret`, split there: the word characters of
/// its word segment (see [`word_segments`]) before the caret, and those
/// after it. Either is empty at the caret when no word touches that side.
pub(crate) fn completion_word(model: &BufferModel, caret: usize) -> (Range<usize>, Range<usize>) {
    let line = content_range(model, model.line_of_offset(caret));
    let text = model.read(line.clone());
    let at = caret - line.start;
    let segments = word_segments(&text);
    let words = segments
        .iter()
        .filter(|(_, _, class)| *class == WordClass::Word);
    let start = words
        .clone()
        .find(|(start, end, _)| *start < at && at <= *end)
        .map_or(at, |(start, _, _)| *start);
    let end = words
        .clone()
        .find(|(start, end, _)| *start <= at && at < *end)
        .map_or(at, |(_, end, _)| *end);
    (line.start + start..caret, caret..line.start + end)
}

impl EditorState {
    /// Open a completion at the caret over the word before it, asking
    /// `providers`; returns the requests to send them.
    pub fn start_completion(
        &mut self,
        providers: Vec<CompletionProviderRegistration>,
        trigger: CompletionTrigger,
        model: &BufferModel,
    ) -> Vec<(CompletionProviderRegistration, CompletionRequest)> {
        self.dismiss_completion();
        if !self.can_edit(model) {
            return Vec::new();
        }
        let caret = to_flat_byte(model, self.cursor_line, self.cursor_col);
        let (prefix, _) = completion_word(model, caret);
        let generation = self.next_completion_generation;
        self.next_completion_generation = self
            .next_completion_generation
            .checked_add(1)
            .expect("completion generation space exhausted");
        let mut controller = CompletionController::new(CompletionOpening {
            revision: model.revision(),
            prefix_range: prefix.clone(),
            prefix: model.read(prefix),
            language_id: model.language_id_at(caret),
            trigger,
            styles: self.settings.completion_styles.clone(),
            generation,
            registrations: providers,
        });
        let requests = controller.take_requests();
        self.completion_surface = Some(CompletionSurface::attach(controller.snapshot().clone()));
        self.completion = Some(controller);
        requests
    }

    /// The requests the open completion owes its providers since the last
    /// call: the new ones that following an edit or an answer made due.
    pub fn take_completion_requests(
        &mut self,
    ) -> Vec<(CompletionProviderRegistration, CompletionRequest)> {
        self.completion
            .as_mut()
            .map(CompletionController::take_requests)
            .unwrap_or_default()
    }

    /// Keep the open completion in step with the caret after this editor
    /// moved it or edited at it: refilter for the new prefix while the caret
    /// stays in the word the completion opened on, or close it.
    pub(crate) fn follow_completion(&mut self, model: &BufferModel) {
        let Some(controller) = self.completion.as_mut() else {
            return;
        };
        let caret = to_flat_byte(model, self.cursor_line, self.cursor_col);
        let (prefix, _) = completion_word(model, caret);
        if self.has_selection
            || self.marked_range_utf16.is_some()
            || prefix.start != controller.prefix_range().start
        {
            self.dismiss_completion();
            return;
        }
        controller.refilter(model.revision(), prefix.clone(), model.read(prefix));
        self.sync_completion_surface();
    }

    /// Show the open completion's current items, or close it when none is
    /// left to show.
    fn sync_completion_surface(&mut self) {
        let Some(controller) = self.completion.as_ref() else {
            return;
        };
        if controller.is_empty() {
            self.dismiss_completion();
        } else if let Some(surface) = self.completion_surface.as_mut() {
            surface.update(controller.snapshot().clone());
        }
    }

    /// Merge a provider's `response` into the open completion, unless the
    /// completion moved on or `buffer` changed since it last followed it.
    pub fn apply_completion_response(
        &mut self,
        response: CompletionResponse,
        buffer: &BufferModel,
    ) -> bool {
        let Some(controller) = self.completion.as_mut() else {
            return false;
        };
        if controller.revision() != buffer.revision() || !controller.apply_response(response) {
            return false;
        }
        self.sync_completion_surface();
        true
    }

    /// Settle provider `registration` as unavailable in the open completion.
    pub fn cancel_completion_provider(&mut self, registration: ProviderRegistrationId) {
        if let Some(controller) = self.completion.as_mut()
            && controller.provider_unavailable(registration)
        {
            self.sync_completion_surface();
        }
    }

    pub fn dismiss_completion(&mut self) {
        self.completion_surface = None;
        self.completion = None;
    }

    /// Move the list's selection by `delta` rows; false without a list.
    pub fn move_completion_selection(&mut self, delta: isize) -> bool {
        let Some(surface) = self.completion_surface.as_mut() else {
            return false;
        };
        surface.move_selection(delta);
        true
    }

    /// Select item `id` of the list.
    pub fn select_completion_item(&mut self, id: CompletionItemId) {
        if let Some(surface) = self.completion_surface.as_mut() {
            surface.select(id);
        }
    }

    /// Replace the typed prefix with the selected item's insertion text, and
    /// with `replace_suffix` the rest of the word after the caret too, as one
    /// undo step. Returns the input that replays the edit, or `None` when
    /// nothing was accepted.
    pub fn accept_selected_completion(
        &mut self,
        replace_suffix: bool,
        buffer: &mut BufferModel,
    ) -> Option<Vec<RecordedCommand>> {
        let selected = self.completion_surface.as_ref()?.selected_item();
        let insert_text = selected
            .and_then(|selected| self.completion.as_ref()?.item(selected))
            .map(|item| item.insert_text.clone());
        self.dismiss_completion();
        let insert_text = insert_text?;
        if !self.can_edit(buffer) {
            return None;
        }
        let caret = to_flat_byte(buffer, self.cursor_line, self.cursor_col);
        let (prefix, suffix) = completion_word(buffer, caret);
        let suffix = if replace_suffix { suffix } else { caret..caret };
        let mut replay = Vec::new();
        let after = buffer.read(suffix.clone()).graphemes(true).count();
        replay.extend((0..after).map(|_| RecordedCommand {
            command: commands::DELETE_FORWARD_COMMAND.to_owned(),
            arguments: knot_protocol::CommandArgumentValue::Null,
        }));
        let before = buffer.read(prefix.clone()).chars().count();
        replay.push(RecordedCommand::typed(&insert_text, before));
        self.break_history_group(buffer);
        self.replace_text_with_grouping(Some(prefix.start..suffix.end), &insert_text, None, buffer);
        self.break_history_group(buffer);
        Some(replay)
    }
}
