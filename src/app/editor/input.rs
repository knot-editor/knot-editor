//! Pointer gestures and platform text input, including IME composition.

use super::gutter::{GutterLane, annotation_runs};
use super::view::{FileHover, HoverTarget, LinkHover};
use super::*;
use crate::app::link_open::link_modifier;
use crate::app::product::KnotWindow;
use crate::app::scrollbar::{self, Axis};
use crate::app::terminal::links::FileLocation;
use knot_model::file_links::{FileLink, find_file_links};

impl EditorView {
    /// Mouse-down hit-tests the click onto a (line, byte_col) caret and moves
    /// it there, on the nearest grapheme boundary. With shift held, the
    /// existing caret becomes the selection anchor and the click position
    /// becomes the new caret (extending the selection); without shift, any
    /// selection is cleared and the caret jumps to the click.
    pub(super) fn on_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drag_anchor = None;
        self.pressed_line_action = None;
        if let Some((drag, offset)) = self.scrollbars.iter().find_map(|&(axis, bounds, scroll)| {
            scrollbar::press(axis, bounds, scroll, ev.position, cx)
        }) {
            self.scrollbar_drag = Some(drag);
            self.scroll_to_bar(drag.axis, offset, cx);
            self.suppress_drag_selection = true;
            cx.stop_propagation();
            return;
        }
        if link_modifier(ev.modifiers) && self.follow_link_at(ev.position, window, cx) {
            self.drag_anchor = None;
            self.suppress_drag_selection = true;
            cx.stop_propagation();
            return;
        }
        self.drag_anchor = None;
        self.model
            .update(cx, |model, _| model.break_history_group());
        self.editor.update(cx, |editor, cx| {
            editor.close_popovers_for_click(cx);
            editor.focus_text(cx)
        });
        let editor = self.editor.read(cx);
        if let Some(&(_, line)) = self
            .fold_placeholders
            .iter()
            .find(|(bounds, _)| bounds.contains(&ev.position))
        {
            self.suppress_drag_selection = true;
            if let Some(lines) = editor.folds().into_iter().find(|lines| lines.start == line) {
                self.editor
                    .update(cx, |editor, cx| editor.unfold(&lines, cx));
            }
            return;
        }
        if let Some(text) = self.virtual_text_at(editor, ev.position)
            && let Some(command) = text.command.clone()
        {
            let (source, range) = (text.source, text.range);
            self.suppress_drag_selection = true;
            self.emit_contribution_action(command, source, range, window, cx);
            return;
        }
        if let Some((lines, reveal)) = self.gap_button_at(editor, ev.position) {
            self.suppress_drag_selection = true;
            self.editor
                .update(cx, |editor, cx| editor.reveal_fold(&lines, reveal, cx));
            return;
        }
        let (line, col) = self.hit_test(editor, ev.position, window, cx);
        let action = match self.gutter_lane_at(ev.position) {
            Some(GutterLane::Markers) => editor
                .gutter_marker(line)
                .and_then(|marker| Some((marker.command.clone()?, marker.source, marker.range))),
            Some(GutterLane::Annotations) => {
                self.suppress_drag_selection = true;
                let row = self.row_at(editor, ev.position);
                if let Some(command) = annotation_runs(editor, &(row..row + 1))
                    .into_iter()
                    .find_map(|(_, run)| run.command.clone())
                {
                    let native_window = window.window_handle();
                    let focus = self.focus.downgrade();
                    cx.defer(move |cx| {
                        crate::app::product::run_line_action(native_window, focus, command, cx)
                    });
                    cx.stop_propagation();
                }
                return;
            }
            Some(GutterLane::Bars) => self
                .deletion_at(editor, ev.position)
                .or_else(|| editor.gutter_bar(line))
                .and_then(|bar| Some((bar.command.clone()?, bar.source, bar.range))),
            Some(GutterLane::Folds) => {
                self.suppress_drag_selection = true;
                self.editor.update(cx, |editor, cx| {
                    editor.toggle_fold_at_line(line, ev.modifiers.alt, cx)
                });
                return;
            }
            Some(GutterLane::Numbers) => {
                self.suppress_drag_selection = false;
                self.drag_anchor = Some(self.editor.update(cx, |editor, cx| {
                    editor.select_lines_from_gutter(line, ev.modifiers.shift, cx)
                }));
                return;
            }
            None => editor
                .contribution_actions()
                .iter()
                .rev()
                .find(|action| {
                    action.line == line
                        && ((action.start == action.end && col == action.start)
                            || (col >= action.start && col < action.end))
                })
                .map(|action| (action.command.clone(), action.source, action.range)),
        };
        if let Some((command, source, range)) = action {
            self.suppress_drag_selection = true;
            self.emit_contribution_action(command, source, range, window, cx);
            return;
        }
        if matches!(
            self.gutter_lane_at(ev.position),
            Some(GutterLane::Markers | GutterLane::Bars)
        ) {
            // The mark lanes select nothing.
            self.suppress_drag_selection = true;
            return;
        }
        self.suppress_drag_selection = false;
        if ev.click_count == 1
            && !ev.modifiers.modified()
            && self.model.read(cx).line_action(line).is_some()
        {
            self.pressed_line_action = Some(line);
        }
        let unit = match ev.click_count {
            _ if ev.modifiers.shift => SelectionUnit::Character,
            0 | 1 => SelectionUnit::Character,
            2 => SelectionUnit::Word,
            _ => SelectionUnit::Line,
        };
        if unit != SelectionUnit::Character {
            let (start, end) = unit_range(self.model.read(cx), unit, line, col);
            self.drag_anchor = Some(DragAnchor { unit, start, end });
            self.editor
                .update(cx, |editor, cx| editor.select_from(start, end, cx));
            return;
        }
        let editor = self.editor.read(cx);
        let anchor = if ev.modifiers.shift {
            editor.anchor()
        } else {
            (line, col)
        };
        self.drag_anchor = Some(DragAnchor {
            unit,
            start: anchor,
            end: anchor,
        });
        self.editor
            .update(cx, |editor, cx| editor.select_from(anchor, (line, col), cx));
    }

    /// Announces a contribution's command and runs it once the current event
    /// has been handled.
    fn emit_contribution_action(
        &mut self,
        command: ContributionCommand,
        source: ContributionSource,
        range: ByteRange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = EditorContributionAction {
            command,
            source,
            range,
            model: self.model.clone(),
            window: window.window_handle(),
            focus: self.focus.downgrade(),
        };
        cx.emit(action.clone());
        cx.defer(move |cx| crate::app::product::run_contribution_action(action, cx));
        cx.stop_propagation();
    }

    /// The painted virtual text under `position`.
    pub(super) fn virtual_text_at<'a>(
        &self,
        editor: &'a Editor,
        position: Point<Pixels>,
    ) -> Option<&'a RenderedVirtualText> {
        if !self.text_bounds().contains(&position) {
            return None;
        }
        let &(_, line, index) = self
            .virtual_text_bounds
            .iter()
            .find(|(bounds, ..)| bounds.contains(&position))?;
        editor.virtual_texts(line).get(index)
    }

    /// The tooltip hit areas over the painted virtual texts that carry a
    /// hover: each a box in the view's coordinates and its message.
    pub(super) fn virtual_text_hover_cells(&self, cx: &App) -> Vec<(Bounds<Pixels>, SharedString)> {
        let editor = self.editor.read(cx);
        let text = self.text_bounds();
        self.virtual_text_bounds
            .iter()
            .filter_map(|&(bounds, line, index)| {
                let hover = editor.virtual_texts(line).get(index)?.hover.as_ref()?;
                // Only the part inside the text area shows.
                let shown = bounds.intersect(&text);
                (shown.size.width > px(0.)).then(|| {
                    (
                        Bounds {
                            origin: shown.origin - self.bounds.origin,
                            size: shown.size,
                        },
                        hover.clone().into(),
                    )
                })
            })
            .collect()
    }

    /// Mouse-up ends a press: a plain click on a line with a line action that
    /// selected nothing runs the line's command against this view.
    pub(super) fn on_mouse_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag_anchor = None;
        if self.scrollbar_drag.take().is_some() {
            cx.notify();
        }
        let Some(line) = self.pressed_line_action.take() else {
            return;
        };
        let editor = self.editor.read(cx);
        if editor.has_selection() || editor.caret().0 != line {
            return;
        }
        let Some(action) = self.model.read(cx).line_action(line).cloned() else {
            return;
        };
        let native_window = window.window_handle();
        let focus = self.focus.downgrade();
        cx.defer(move |cx| crate::app::product::run_line_action(native_window, focus, action, cx));
    }

    /// The hidden fold's lines and the reveal its button under `position` runs.
    pub(super) fn gap_button_at(
        &self,
        editor: &Editor,
        position: Point<Pixels>,
    ) -> Option<(Range<usize>, FoldReveal)> {
        let text = self.text_bounds();
        if !text.contains(&position) {
            return None;
        }
        let row = (f32::from(position.y - text.origin.y) / self.metrics.line_height
            + editor.scroll_top())
        .floor()
        .max(0.) as usize;
        let lines = editor.wrap().gap_row(row)?;
        let buttons = super::gap::gap_buttons(
            &lines,
            editor.line_count(),
            self.metrics.line_height,
            self.cell_width,
            self.metrics.scale(),
        );
        let reveal = super::gap::gap_button_at(&buttons, f32::from(position.x - text.origin.x))?;
        Some((lines, reveal))
    }

    /// The tooltip hit areas over the visible gap rows' buttons: each a box
    /// in the view's coordinates and what the button does.
    pub(super) fn gap_hover_cells(&self, cx: &App) -> Vec<(Bounds<Pixels>, SharedString)> {
        let editor = self.editor.read(cx);
        let count = editor.fold_reveal_lines(cx);
        let line_height = self.metrics.line_height;
        let text = self.text_bounds();
        let mut cells = Vec::new();
        for row in editor.visible_rows() {
            let Some(lines) = editor.wrap().gap_row(row) else {
                continue;
            };
            let buttons = super::gap::gap_buttons(
                &lines,
                editor.line_count(),
                line_height,
                self.cell_width,
                self.metrics.scale(),
            );
            let y = px((row as f32 - editor.scroll_top()) * line_height);
            for button in buttons {
                cells.push((
                    Bounds {
                        origin: point(text.origin.x - self.bounds.origin.x + px(button.x.start), y),
                        size: size(px(button.x.end - button.x.start), px(line_height)),
                    },
                    super::gap::gap_tooltip(button.reveal, &lines, count).into(),
                ));
            }
        }
        cells
    }

    /// The line and column under `position`, if it is over a line's text.
    fn text_position_at(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<(usize, usize)> {
        if !self.text_bounds().contains(&position) {
            return None;
        }
        let editor = self.editor.read(cx);
        let row = (f32::from(position.y - self.text_bounds().origin.y) / self.metrics.line_height
            + editor.scroll_top())
        .floor()
        .max(0.) as usize;
        if editor.wrap().block_row(row).is_some()
            || editor.wrap().zone_row(row).is_some()
            || editor.wrap().gap_row(row).is_some()
        {
            return None;
        }
        Some(self.hit_test(editor, position, window, cx))
    }

    /// The URL written at `line` and `col`.
    fn url_at(&self, line: usize, col: usize, cx: &App) -> Option<LinkHover> {
        let link = knot_model::links::link_at(&line_text(self.model.read(cx), line), col)?;
        Some(LinkHover {
            line,
            range: link.range,
            target: HoverTarget::Url(link.uri),
        })
    }

    /// Underlines the link under the pointer while the link modifier is
    /// held: a URL at once, a file location once it resolves to files.
    pub(super) fn update_link_hover(
        &mut self,
        position: Point<Pixels>,
        modifiers: Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let at = link_modifier(modifiers)
            .then(|| self.text_position_at(position, window, cx))
            .flatten();
        let mut hover = at.and_then(|(line, col)| self.url_at(line, col, cx));
        let file = match (at, &hover) {
            (Some((line, col)), None) => self.file_link_at(line, col, cx),
            _ => None,
        };
        match file {
            None => self.file_hover = None,
            Some((line, link)) => {
                let revision = self.model.read(cx).revision();
                let current = self.file_hover.as_ref().filter(|hover| {
                    hover.line == line && hover.revision == revision && hover.link == link
                });
                match current {
                    Some(current) => {
                        hover = current
                            .locations
                            .clone()
                            .filter(|locations| !locations.is_empty())
                            .map(|locations| LinkHover {
                                line,
                                range: link.range.clone(),
                                target: HoverTarget::Files(locations),
                            });
                    }
                    None => self.resolve_file_hover(line, revision, link, window, cx),
                }
            }
        }
        if hover != self.link_hover {
            self.link_hover = hover;
            cx.notify();
        }
    }

    /// The file location written at `line` and `col`, which may name no file.
    fn file_link_at(&self, line: usize, col: usize, cx: &App) -> Option<(usize, FileLink)> {
        let text = line_text(self.model.read(cx), line);
        find_file_links(&text, false, true)
            .into_iter()
            .find(|link| link.range.contains(&col))
            .map(|link| (line, link))
    }

    /// Starts looking up the files `link` names in the background, against
    /// the document's folder and the window's workspace.
    fn resolve_file_hover(
        &mut self,
        line: usize,
        revision: u64,
        link: FileLink,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let document = self.document_uri(cx);
        let Some(search) =
            KnotWindow::editor_file_search(window.window_handle(), document.as_ref(), cx)
        else {
            self.file_hover = None;
            return;
        };
        let job = link.clone();
        let task = cx.spawn(async move |this, cx| {
            let found = search.find(&job.target).await;
            let locations = found
                .into_iter()
                .map(|uri| FileLocation {
                    uri,
                    line: job.line,
                    column: job.column,
                })
                .collect();
            this.update(cx, |view, cx| {
                view.finish_file_hover(line, revision, &job, locations, cx)
            })
            .ok();
        });
        self.file_hover = Some(FileHover {
            line,
            revision,
            link,
            locations: None,
            _task: task,
        });
    }

    /// Keeps the files found for the location still under the pointer in
    /// the text it was found in, and underlines it when there are any.
    pub(super) fn finish_file_hover(
        &mut self,
        line: usize,
        revision: u64,
        link: &FileLink,
        locations: Vec<FileLocation>,
        cx: &mut Context<Self>,
    ) {
        let Some(hover) = self.file_hover.as_mut() else {
            return;
        };
        if hover.line != line
            || hover.revision != revision
            || hover.link != *link
            || revision != self.model.read(cx).revision()
        {
            return;
        }
        if !locations.is_empty() {
            self.link_hover = Some(LinkHover {
                line,
                range: link.range.clone(),
                target: HoverTarget::Files(locations.clone()),
            });
            cx.notify();
        }
        hover.locations = Some(locations);
    }

    /// Follows the link at `position`: a URL opens in the browser, the
    /// files of a resolved location open in the window. False when there
    /// is none.
    fn follow_link_at(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((line, col)) = self.text_position_at(position, window, cx) else {
            return false;
        };
        if let Some(url) = self.url_at(line, col, cx) {
            if let HoverTarget::Url(uri) = &url.target {
                (self.open_link)(uri, cx);
            }
            return true;
        }
        let Some(LinkHover {
            target: HoverTarget::Files(locations),
            ..
        }) = self
            .link_hover
            .clone()
            .filter(|hover| hover.line == line && hover.range.contains(&col))
        else {
            return false;
        };
        let row_top = self.text_bounds().origin.y
            + px(((f32::from(position.y - self.text_bounds().origin.y)
                / self.metrics.line_height)
                .floor())
                * self.metrics.line_height);
        let anchor = Bounds::new(
            point(position.x, row_top),
            size(px(self.cell_width), px(self.metrics.line_height)),
        );
        (self.open_files)(window.window_handle(), &locations, anchor, cx);
        true
    }

    /// Follows the URL or file location under the caret, in Knot and the
    /// browser or, when `external`, handed to the system. A file location
    /// resolves in the background. False when none is written there.
    pub(crate) fn open_link_at_caret(
        &mut self,
        external: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (line, col) = self.editor.read(cx).caret();
        if let Some(LinkHover {
            target: HoverTarget::Url(uri),
            ..
        }) = self.url_at(line, col, cx)
        {
            if external {
                crate::app::link_open::open_external(&uri, cx);
            } else {
                (self.open_link)(&uri, cx);
            }
            return true;
        }
        let Some((_, link)) = self.file_link_at(line, col, cx) else {
            return false;
        };
        let document = self.document_uri(cx);
        let handle = window.window_handle();
        let Some(search) = KnotWindow::editor_file_search(handle, document.as_ref(), cx) else {
            return false;
        };
        let below = self.caret_menu_position(window, cx);
        let anchor = Bounds::new(
            point(below.x, below.y - px(self.metrics.line_height)),
            size(px(self.cell_width), px(self.metrics.line_height)),
        );
        let revision = self.model.read(cx).revision();
        cx.spawn(async move |this, cx| {
            let locations: Vec<FileLocation> = search
                .find(&link.target)
                .await
                .into_iter()
                .map(|uri| FileLocation {
                    uri,
                    line: link.line,
                    column: link.column,
                })
                .collect();
            this.update(cx, |view, cx| {
                if locations.is_empty() || view.model.read(cx).revision() != revision {
                    return;
                }
                if external {
                    crate::app::link_open::open_external(&locations[0].uri.to_string(), cx);
                } else {
                    (view.open_files)(handle, &locations, anchor, cx);
                }
            })
            .ok();
        })
        .detach();
        true
    }

    /// A right-click prepares the editor's context menu, which the window
    /// opens: the caret moves to the click unless it is inside the
    /// selection. The gutter has no menu.
    pub(super) fn on_right_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor
            .update(cx, |editor, cx| editor.close_popovers_for_click(cx));
        if self.gutter_lane_at(ev.position).is_some() {
            cx.stop_propagation();
            return;
        }
        self.editor.update(cx, |editor, cx| editor.focus_text(cx));
        let at = self.hit_test(self.editor.read(cx), ev.position, window, cx);
        self.editor
            .update(cx, |editor, cx| editor.place_for_context_menu(at, cx));
    }

    /// Where a menu opened from the keyboard appears: below the caret.
    pub(crate) fn caret_menu_position(&self, window: &Window, cx: &App) -> Point<Pixels> {
        let editor = self.editor.read(cx);
        let row = editor.shown_row(self.model.read(cx), editor.caret_row());
        point(
            self.text_bounds().origin.x + self.x_in_row(editor, &row, editor.caret().1, window, cx),
            self.bounds.origin.y
                + px((row.index as f32 + 1. - editor.scroll_top()) * self.metrics.line_height),
        )
    }

    /// Mouse-move while the left button is held extends the selection from
    /// the anchor (the position, word, or line where the drag began) to the
    /// position, word, or line under the pointer. Window-level pointer
    /// listeners keep the gesture active outside the pane.
    pub(super) fn on_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(drag) = self.scrollbar_drag {
            if ev.pressed_button == Some(MouseButton::Left) {
                if let Some(&(_, bounds, scroll)) =
                    self.scrollbars.iter().find(|bar| bar.0 == drag.axis)
                {
                    let offset = drag.offset(bounds, scroll, ev.position, cx);
                    self.scroll_to_bar(drag.axis, offset, cx);
                }
                return;
            }
            self.scrollbar_drag = None;
        }
        let over = self.scrollbars.iter().find_map(|&(axis, bounds, scroll)| {
            scrollbar::hovered(axis, bounds, scroll, ev.position, cx).then_some(axis)
        });
        if over != self.scrollbar_hover {
            self.scrollbar_hover = over;
            cx.notify();
        }
        self.update_link_hover(ev.position, ev.modifiers, window, cx);
        let hovered = self.bounds.contains(&ev.position)
            && f32::from(ev.position.x - self.bounds.origin.x) < self.gutter.width;
        if hovered != self.gutter_hovered {
            self.gutter_hovered = hovered;
            cx.notify();
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag_anchor = None;
            self.suppress_drag_selection = false;
            return;
        }
        if self.suppress_drag_selection {
            return;
        }
        let Some(anchor) = self.drag_anchor else {
            return;
        };
        let (line, col) = self.hit_test(self.editor.read(cx), ev.position, window, cx);
        // Extending by units keeps the clicked unit selected and reaches the
        // far edge of the unit under the pointer.
        let (hovered_start, hovered_end) = unit_range(self.model.read(cx), anchor.unit, line, col);
        let (fixed, moving) = if hovered_start < anchor.start {
            (anchor.end, hovered_start)
        } else {
            (anchor.start, hovered_end.max(anchor.end))
        };
        self.editor
            .update(cx, |editor, cx| editor.select_from(fixed, moving, cx));
    }

    /// Scroll so the bar along `axis` shows `offset`, in the unit its
    /// scrollbar measures: pixels.
    fn scroll_to_bar(&mut self, axis: Axis, offset: f32, cx: &mut Context<Self>) {
        let line_height = self.metrics.line_height;
        let max_x = self.max_scroll_x(self.editor.read(cx));
        self.editor.update(cx, |editor, cx| match axis {
            Axis::Vertical => {
                let rows = offset / line_height - editor.scroll_top();
                editor.scroll_by(rows, 0., max_x, cx);
            }
            Axis::Horizontal => {
                let dx = offset - editor.scroll_x();
                editor.scroll_by(0., dx, max_x, cx);
            }
        });
    }

    /// The display row under the vertical position of `p`.
    fn row_at(&self, editor: &Editor, p: Point<Pixels>) -> usize {
        (f32::from(p.y - self.bounds.origin.y) / self.metrics.line_height + editor.scroll_top())
            .floor()
            .max(0.) as usize
    }

    /// Map a window-space point to a (line, byte_col) caret position using the
    /// last paint's `bounds`. The candidate positions are grapheme boundaries,
    /// not glyph starts: a single emoji glyph may cover multiple UTF-8 code
    /// points, and its start alone is not enough to place a caret on either
    /// visible edge.
    pub(super) fn hit_test(
        &self,
        editor: &Editor,
        p: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> (usize, usize) {
        let origin = self.text_bounds().origin;
        let row = (f32::from(p.y - origin.y) / self.metrics.line_height + editor.scroll_top())
            .floor()
            .max(0.) as usize;
        // A block or zone holds no caret: a point on one is the start of its
        // line.
        if let Some(block) = editor.wrap().block_row(row) {
            return (block.line, 0);
        }
        if editor.wrap().zone_row(row).is_some() || editor.wrap().gap_row(row).is_some() {
            return (editor.wrap().position(row).0, 0);
        }
        self.column_for_x(
            editor,
            row,
            p.x - origin.x + px(editor.scroll_x()),
            window,
            cx,
        )
    }
}

impl EntityInputHandler for EditorView {
    /// Return the text at the given document-wide UTF-16 range. Report
    /// scalar-aligned offsets when a request splits a UTF-16 surrogate pair.
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let model = self.model.read(cx);
        let start = model.offset_of_utf16(range.start);
        let end = model.offset_of_utf16(range.end);
        if start > end {
            return None;
        }
        *adjusted = Some(model.utf16_of_offset(start)..model.utf16_of_offset(end));
        Some(model.read(start..end))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(self.editor.read(cx).selected_utf16(cx))
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.editor.read(cx).marked_range_utf16()
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.unmark_text(cx));
    }

    /// The `insertText:` callback, which commits text into the document
    /// unless the session takes it, to hold behind a command or to route to
    /// a text binding.
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        knot_model::perf::trace_key("insert_text");
        if let Some(route) = cx
            .try_global::<crate::app::commands::key_hold::TypedTextRouter>()
            .map(|router| router.0)
            && route(&self.editor, text, window, cx)
        {
            return;
        }
        self.editor
            .update(cx, |editor, cx| editor.type_input(range, text, cx));
        if let Some(observe) = cx
            .try_global::<crate::app::commands::key_hold::TypedTextObserver>()
            .map(|observer| observer.0)
        {
            observe(&self.editor, text, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.mark_text(range, new_text, new_selected_range, cx)
        });
    }

    /// Return the bounds (in window-local px) of the given UTF-16 range, used
    /// by macOS to position the IME candidate window: from the start
    /// column's x to the end column's x on the start's row.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let editor = self.editor.read(cx);
        let model = self.model.read(cx);
        let start = flat_utf16_to_position(model, range_utf16.start);
        let end = flat_utf16_to_position(model, range_utf16.end);
        let row = editor.shown_row(model, editor.wrap().row_of(start.0, start.1));
        let top = element_bounds.origin.y
            + px((row.index as f32 - editor.scroll_top()) * self.metrics.line_height);
        let x0 = self.x_in_row(editor, &row, start.1, window, cx);
        let x1 = if row.holds(end) {
            self.x_in_row(editor, &row, end.1, window, cx)
        } else {
            element_bounds.size.width
        };
        let (origin_x, width) = if x0 > x1 {
            (x1, (x0 - x1).max(px(1.)))
        } else {
            (x0, (x1 - x0).max(px(1.)))
        };
        Some(Bounds {
            origin: point(element_bounds.origin.x + origin_x, top),
            size: size(width, px(self.metrics.line_height)),
        })
    }

    /// Map a window-space point to a flat UTF-16 offset, for IME hit-testing.
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let (line, col) = self.hit_test(self.editor.read(cx), point, window, cx);
        Some(to_flat_utf16(self.model.read(cx), line, col))
    }
}
