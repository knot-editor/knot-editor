//! The editor element: layout, viewport-culled painting, and IME registration.

use super::gap::{GapPaint, gap_buttons, gap_icon_size, gap_label, gap_padding};
use super::*;
use crate::app::convert::ThemePaint as _;
use crate::app::design_system;
use crate::app::scrollbar::{Axis, Scroll, hovered, paint_track};
use crate::app::zoom;

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        knot_model::perf::trace_render();
        window.on_next_frame(|_, _| knot_model::perf::trace_frame_end());
        if let Some(document) = self
            .model
            .update(cx, |model, _| model.take_frame_milestone())
        {
            window.on_next_frame(move |_, cx| {
                knot_model::perf::document_milestone("first frame showing the document", &document);
                crate::app::perf::document_shown(&document, cx);
            });
        }
        let focused = self.focus.is_focused(window);
        if focused != self.history_was_focused {
            self.model
                .update(cx, |model, _| model.break_history_group());
            self.history_was_focused = focused;
        }
        self.update_caret_blink(focused, cx);
        self.follow_bar_focus(window, cx);
        self.follow_content_focus(window, cx);
        self.measure_zones(cx);
        let breadcrumbs = self.render_breadcrumbs(window, cx);
        let bars = self.render_bars(cx);
        let entity = cx.entity();
        let editor = self.editor.read(cx);
        let mut key_context = KeyContext::default();
        key_context.add(EDITOR_KEY_CONTEXT);
        let completion = editor.completion_surface().map(|surface| {
            let anchor = self.completion_anchor(editor, window, cx);
            crate::app::completion::render_completion(surface, anchor, self.editor.clone(), cx)
        });
        let popovers = self.render_popovers(cx);
        let zones = self.render_zones(cx);
        let hover_cells = self.gutter_hover_cells(cx).into_iter().enumerate().map(
            |(index, (bounds, message))| {
                // Invisible, and no handler: the gutter's own pointer
                // handling on the view still sees every event.
                div()
                    .id(("gutter-hover", index))
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .tooltip(crate::app::tooltip::tooltip(message))
            },
        );
        let gap_color = theme(cx).paint_color(color::EDITOR_FOLD_PLACEHOLDER);
        let gap_cells =
            self.gap_hover_cells(cx)
                .into_iter()
                .enumerate()
                .map(|(index, (bounds, message))| {
                    div()
                        .id(("gap-hover", index))
                        .absolute()
                        .left(bounds.origin.x)
                        .top(bounds.origin.y)
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                        .hover(move |style| {
                            style.bg(gap_color.opacity(design_system::opacity::FAINT))
                        })
                        .tooltip(crate::app::tooltip::tooltip(message))
                });
        let virtual_text_cells = self
            .virtual_text_hover_cells(cx)
            .into_iter()
            .enumerate()
            .map(|(index, (bounds, message))| {
                div()
                    .id(("virtual-text-hover", index))
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .tooltip(crate::app::tooltip::tooltip(message))
            });
        let framed = self.rendering.framed;
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(breadcrumbs)
            .children(bars)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(EditorElement { entity })
                    .children(hover_cells)
                    .children(gap_cells)
                    .children(virtual_text_cells)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .overflow_hidden()
                            .children(zones),
                    )
                    .children(completion)
                    .children(popovers),
            );
        // A text field: inset from the edges, in a rounded border that shows
        // focus, the text clear of its top.
        let body = if framed {
            let border = if focused {
                color::INPUT_FOCUSED_BORDER
            } else {
                color::INPUT_BORDER
            };
            body.border_1()
                .rounded(zoom::rems(design_system::text_field::RADIUS))
                .border_color(theme(cx).paint_color(border))
                .bg(theme(cx).paint_color(color::INPUT_BACKGROUND))
                .pt(zoom::rems(design_system::text_field::PADDING_TOP))
        } else {
            body
        };
        div()
            .id(("editor", self.element_id))
            .size_full()
            .flex()
            .flex_col()
            .when(framed, |root| {
                root.px(zoom::rems(design_system::text_field::MARGIN_X))
                    .pt(zoom::rems(design_system::text_field::MARGIN_TOP))
                    .pb(zoom::rems(design_system::text_field::MARGIN_BOTTOM))
            })
            .when(!framed, |root| {
                root.bg(theme(cx).paint_color(color::EDITOR_BACKGROUND))
            })
            // Track focus so clicking the pane focuses this view (gpui
            // auto-focuses a tracked element on mouse-down) and so on_key_down
            // listeners below actually receive keystrokes.
            .track_focus(&self.focus)
            .key_context(key_context)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.editor
                    .update(cx, |editor, cx| editor.close_popovers_for_click(cx));
            }))
            .on_modifiers_changed(cx.listener(|this, ev: &ModifiersChangedEvent, window, cx| {
                this.update_link_hover(window.mouse_position(), ev.modifiers, window, cx)
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            // Mouse-move extends the selection while the left button is held
            // (drag-select). `MouseMoveEvent::dragging()` is true when the
            // platform reports the left button as currently pressed, so the
            // handler self-gates and we don't need a separate mouse-up.
            // Scroll wheel: accumulate pixel delta, clamp against the real
            // viewport height (written each paint by the element). macOS
            // "natural" scroll: trackpad two-finger gesture down moves the
            // content up, i.e. the viewport descends — scroll increases.
            // ScrollEvent delta is positive for swipes upward (toward
            // content top), so we invert it here.
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.on_scroll(ev, cx)))
            .child(body)
    }
}
impl EditorView {
    /// The furthest the text scrolls sideways, in pixels; wrapped text never
    /// does.
    pub(super) fn max_scroll_x(&self, editor: &Editor) -> f32 {
        if editor.wrap().width().is_some() {
            0.
        } else {
            (self.max_line_width + 2. - f32::from(self.text_bounds().size.width)).max(0.)
        }
    }

    /// The wheel: scroll the text, and swallow the event when it moved, so
    /// that an editor inside a zone passes the wheel on to the editor around
    /// it only when it cannot scroll further.
    pub(super) fn on_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let (dx, dy) = match ev.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(p) => (
                p.x * self.metrics.line_height,
                p.y * self.metrics.line_height,
            ),
        };
        let rows = -dy / self.metrics.line_height;
        let scrolled = self.editor.update(cx, |editor, cx| {
            let max_x = self.max_scroll_x(editor);
            let before = (editor.scroll_top(), editor.scroll_x());
            editor.scroll_by(rows, -dx, max_x, cx);
            before != (editor.scroll_top(), editor.scroll_x())
        });
        if scrolled {
            cx.stop_propagation();
        }
    }
}

/// The custom `Element`. Owns no state itself; reads everything from the
/// `EditorView` entity and its editor each layout/paint. Implements `Element` directly
/// (not `RenderOnce`) per the `Element` module doc's recommendation for
/// code editors.
pub(super) struct EditorElement {
    entity: Entity<EditorView>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorHitboxes;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (gutter, markers) = self.entity.update(cx, |view, cx| {
            view.scale_factor = window.scale_factor();
            view.update_metrics(cx);
            view.update_gutter_layout(window, cx);
            view.update_wrap(
                bounds.size.width - px(view.gutter.width).min(bounds.size.width),
                window,
                cx,
            );
            let editor = view.editor.read(cx);
            let rows = editor.visible_rows();
            let line_height = view.metrics.line_height;
            let row_bounds = |rows: Range<usize>, x: f32, width: f32| Bounds {
                origin: point(
                    bounds.origin.x + px(x),
                    bounds.origin.y + px((rows.start as f32 - editor.scroll_top()) * line_height),
                ),
                size: size(px(width), px(rows.len() as f32 * line_height)),
            };
            let mut markers = editor
                .gutter_markers()
                .iter()
                .filter(|marker| marker.command.is_some())
                .map(|marker| editor.wrap().first_row(marker.line))
                .filter(|row| rows.contains(row))
                .map(|row| row_bounds(row..row + 1, 0., view.gutter.markers_width))
                .collect::<Vec<_>>();
            markers.extend(
                gutter::annotation_runs(editor, &rows)
                    .into_iter()
                    .filter(|(_, run)| run.command.is_some())
                    .map(|(span, _)| {
                        row_bounds(
                            span,
                            view.gutter.markers_width,
                            view.gutter.annotations_end - view.gutter.markers_width,
                        )
                    }),
            );
            markers.extend(
                gutter::bar_marks(editor, &rows)
                    .into_iter()
                    .filter(|(_, bar)| bar.command.is_some())
                    .map(|(span, bar)| {
                        let cell = row_bounds(span, view.gutter.bars_start, view.gutter.bars_width);
                        if bar.style != GutterStyle::Deletion {
                            return cell;
                        }
                        // A wedge's target straddles the boundary it points at.
                        let edge = if bar.below {
                            cell.origin.y + cell.size.height
                        } else {
                            cell.origin.y
                        };
                        Bounds {
                            origin: point(cell.origin.x, edge - px(line_height / 2.)),
                            size: size(cell.size.width, px(line_height)),
                        }
                    }),
            );
            // The gutter beside a zone toggles the hunk of its line, as the mark does.
            let last_line = editor.line_count().saturating_sub(1);
            for (key, span) in editor.wrap().zone_frames() {
                let Some(zone) = editor.zones().by_key(key) else {
                    continue;
                };
                let line = zone.spec.line.min(last_line);
                if !editor
                    .gutter_bars()
                    .iter()
                    .any(|bar| bar.line == line && bar.command.is_some())
                {
                    continue;
                }
                let span = span.start.max(rows.start)..span.end.min(rows.end);
                if !span.is_empty() {
                    markers.push(row_bounds(
                        span,
                        view.gutter.bars_start,
                        view.gutter.bars_width,
                    ));
                }
            }
            // A gap row's buttons run commands too.
            for row in rows.clone() {
                let Some(lines) = editor.wrap().gap_row(row) else {
                    continue;
                };
                let buttons = gap_buttons(
                    &lines,
                    editor.line_count(),
                    line_height,
                    view.cell_width,
                    view.metrics.scale(),
                );
                markers.extend(buttons.iter().map(|button| {
                    row_bounds(
                        row..row + 1,
                        view.gutter.width + button.x.start,
                        button.x.end - button.x.start,
                    )
                }));
            }
            (view.gutter, markers)
        });
        let gutter_width = px(gutter.width).min(bounds.size.width);
        let text = Bounds {
            origin: point(bounds.origin.x + gutter_width, bounds.origin.y),
            size: size(bounds.size.width - gutter_width, bounds.size.height),
        };
        EditorHitboxes {
            text: window.insert_hitbox(text, HitboxBehavior::Normal),
            markers: markers
                .into_iter()
                .map(|bounds| window.insert_hitbox(bounds, HitboxBehavior::Normal))
                .collect(),
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitboxes: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The gutter keeps the default arrow; markers that run a command and
        // the link under the pointer show a hand.
        window.set_cursor_style(CursorStyle::IBeam, &hitboxes.text);
        if self.entity.read(cx).link_hover.is_some() {
            window.set_cursor_style(CursorStyle::PointingHand, &hitboxes.text);
        }
        for marker in &hitboxes.markers {
            window.set_cursor_style(CursorStyle::PointingHand, marker);
        }
        self.entity.update(cx, |view, cx| {
            let resized = view.bounds.size != bounds.size;
            view.bounds = bounds;
            let rows = f32::from(bounds.size.height) / view.metrics.line_height;
            let reveal_x = view.editor.update(cx, |editor, cx| {
                let top = editor.scroll_top();
                let reveal_x = editor.lay_out(rows, resized);
                if editor.scroll_top() != top {
                    cx.emit(Scrolled);
                }
                if editor.state.note_laid_out_viewport() {
                    cx.emit(ViewportChanged);
                }
                editor.model.update(cx, |buffer, cx| {
                    if editor.state.report_visible_range(buffer) {
                        cx.notify();
                    }
                });
                reveal_x
            });
            if reveal_x {
                let x = f32::from(view.caret_x(view.editor.read(cx), window, cx));
                let width = f32::from(view.text_bounds().size.width);
                view.editor
                    .update(cx, |editor, _| editor.reveal_x(x, width));
            }
        });
        {
            let view = self.entity.read(cx);
            let model = view.model.read(cx);
            knot_model::perf::trace_paint(
                model.revision(),
                view.editor.read(cx).selection(cx),
                model.syntax_generation(),
            );
        }
        let drag_listener = window.listener_for(&self.entity, EditorView::on_mouse_move);
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                drag_listener(event, window, cx);
            }
        });
        let release_listener = window
            .listener_for(&self.entity, |view, _: &MouseUpEvent, window, cx| {
                view.on_mouse_up(window, cx)
            });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                release_listener(event, window, cx);
            }
        });
        let (scroll_x, metrics, cell_width, base_font, placeholder, rulers) = {
            let view = self.entity.read(cx);
            let scroll_x = view.editor.read(cx).scroll_x();
            let rulers = view
                .ruler_columns(cx)
                .into_iter()
                .map(|column| view.ruler_x(column, scroll_x))
                .collect::<Vec<_>>();
            (
                scroll_x,
                view.metrics,
                view.cell_width,
                view.font.clone(),
                view.placeholder
                    .clone()
                    .filter(|_| view.model.read(cx).is_empty()),
                rulers,
            )
        };
        // Read the view state, compute the visible rows, then read just the
        // visible lines and their runs out of the model before painting:
        // `ShapedLine::paint` takes `cx: &mut App`, but `entity.read(cx)`
        // borrows `cx: &App` for as long as the borrow lives. We also pull the
        // caret, focus handle, and theme colors so we can paint without
        // re-borrowing.
        let (
            scroll,
            scroll_max,
            vis,
            tab_size,
            caret,
            selection,
            marked,
            link,
            brackets,
            fills,
            gutter,
            line_highlight,
            colors,
            focus_handle,
            entity,
            (blocks, gaps),
        ): EditorPaintState = {
            let view = self.entity.read(cx);
            let editor = view.editor.read(cx);
            let model = view.model.read(cx);
            let theme = theme(cx);
            let max = editor.max_scroll_rows() * metrics.line_height;
            let rows = editor.visible_rows();
            let lines = editor.visible_lines();
            view.cache_syntax(model, lines.clone());
            // Each row reads and highlights only the bytes it shows.
            let mut vis: Vec<PaintRow> = Vec::new();
            let mut blocks: Vec<BlockPaint> = Vec::new();
            let mut gaps: Vec<GapPaint> = Vec::new();
            let whitespace = view.render_whitespace(cx);
            let selected = editor.selection_range();
            // The trailing whitespace start of the last line measured.
            let mut trailing: Option<(usize, usize)> = None;
            for index in rows.clone() {
                if let Some(lines) = editor.wrap().gap_row(index) {
                    gaps.push(GapPaint {
                        index,
                        lines,
                        line_count: editor.line_count(),
                    });
                    continue;
                }
                // Block rows belong to no line: they paint apart from the text.
                if let Some(block) = editor.wrap().block_row(index) {
                    blocks.push(view.block_paint(index, &block, theme, whitespace));
                    continue;
                }
                if editor.wrap().zone_row(index).is_some() {
                    continue;
                }
                let row = editor.shown_row(model, index);
                let shown = view.shown_row(editor, &row, cx);
                let marks = if whitespace == RenderWhitespace::None {
                    Vec::new()
                } else {
                    let trailing_start = match trailing {
                        Some((line, start)) if line == row.line => start,
                        _ => {
                            let range = model.line_range(row.line);
                            let start = trailing_whitespace_start(&model.read(range));
                            trailing = Some((row.line, start));
                            start
                        }
                    };
                    let selection = selected.and_then(|(start, end)| {
                        let (begins, ends) = row.span(start, end)?;
                        Some(begins.unwrap_or(row.range.start)..ends.unwrap_or(row.range.end))
                    });
                    whitespace_marks(
                        &shown.text,
                        &row.range,
                        trailing_start,
                        selection,
                        whitespace,
                    )
                };
                vis.push(PaintRow {
                    marks,
                    shown,
                    folded: row.last && editor.is_fold_start(row.line),
                    virtual_texts: if row.last {
                        view.virtual_text_paint(editor, row.line, cx)
                    } else {
                        Vec::new()
                    },
                    row,
                });
            }
            // Only paint the caret when it's shown in its blink cycle and on a
            // visible row; otherwise it is clipped anyway, so skip the
            // shaping cost.
            let caret = (view.caret_blink.visible && rows.contains(&editor.caret_row()))
                .then(|| (editor.caret().0, editor.caret().1, editor.caret_shape()));
            // Convert marked UTF-16 range to (line, byte_col) start/end for
            // underline painting.
            let marked = editor.marked_range_utf16().as_ref().map(|mr| {
                let s = flat_utf16_to_position(model, mr.start);
                let e = flat_utf16_to_position(model, mr.end);
                (s, e)
            });
            let brackets = editor
                .matched_brackets(model)
                .into_iter()
                .flatten()
                .map(|range| {
                    let (line, start) = flat_byte_to_position(model, range.start);
                    (line, start, start + range.len())
                })
                .filter(|(line, ..)| lines.contains(line))
                .collect();
            let fills = decoration_fills(editor.decorations(), vis.iter().map(|row| &row.row))
                .into_iter()
                .map(|fill| (fill.row, fill.columns, theme.paint_color(fill.key)))
                .collect();
            // Numbers and markers show on each line's first row.
            let first_row = |line: usize| {
                Some(editor.wrap().first_row(line))
                    .filter(|row| rows.contains(row) && !editor.wrap().is_hidden(line))
            };
            let folds = match view.gutter.folding {
                crate::app::settings::Folding::Off => Vec::new(),
                folding => {
                    let show =
                        folding == crate::app::settings::Folding::Always || view.gutter_hovered;
                    editor
                        .fold_marks(lines.clone(), cx)
                        .into_iter()
                        .filter(|(_, collapsed)| show || *collapsed)
                        .filter_map(|(line, collapsed)| Some((first_row(line)?, collapsed)))
                        .collect()
                }
            };
            let show_gutter = view.shows_gutter(cx);
            let bar_marks = if show_gutter {
                gutter::bar_marks(editor, &rows)
            } else {
                Vec::new()
            };
            let gutter = GutterPaint {
                layout: view.gutter,
                folds,
                numbers: view
                    .gutter_numbers(editor, rows.clone())
                    .into_iter()
                    .map(|(row, label, active)| (row, label.to_string().into(), active))
                    .collect(),
                markers: if show_gutter {
                    editor
                        .gutter_markers()
                        .iter()
                        .filter_map(|marker| {
                            Some((first_row(marker.line)?, theme.paint_color(&marker.key)))
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                annotations: if show_gutter {
                    gutter::annotation_runs(editor, &rows)
                        .into_iter()
                        .map(|(span, run)| AnnotationPaint {
                            text_row: {
                                // A row scrolled partly out of view would clip the text.
                                let whole = editor.scroll_top().ceil() as usize;
                                if span.contains(&whole) {
                                    span.start.max(whole)
                                } else {
                                    span.start
                                }
                            },
                            span,
                            text: run.text.clone().into(),
                            color: theme.paint_color(
                                run.color.as_deref().unwrap_or(color::GUTTER_ANNOTATION),
                            ),
                            background: run.background.as_deref().map(|key| theme.paint_color(key)),
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                bars: bar_marks
                    .iter()
                    .filter(|(_, bar)| bar.style == GutterStyle::Bar)
                    .map(|(span, bar)| (span.clone(), theme.paint_color(&bar.key)))
                    .collect(),
                wedges: bar_marks
                    .iter()
                    .filter(|(_, bar)| bar.style == GutterStyle::Deletion)
                    .map(|(span, bar)| (span.start, bar.below, theme.paint_color(&bar.key)))
                    .collect(),
                background: theme.paint_color(if view.rendering.framed {
                    color::INPUT_BACKGROUND
                } else {
                    color::EDITOR_GUTTER_BACKGROUND
                }),
                number: theme.paint_color(color::EDITOR_LINE_NUMBER),
                active_number: theme.paint_color(color::EDITOR_LINE_NUMBER_ACTIVE),
            };
            let line_highlight = editor
                .highlighted_line()
                .filter(|_| show_gutter)
                .map(|line| editor.wrap().rows(line))
                .map(|lit| lit.start.max(rows.start)..lit.end.min(rows.end))
                .filter(|lit| !lit.is_empty());
            (
                editor.scroll_top() * metrics.line_height,
                max,
                vis,
                editor.tab_size(model, cx),
                caret,
                editor.selection_range(),
                marked,
                view.link_hover.as_ref().map(|hover| {
                    (
                        (hover.line, hover.range.start),
                        (hover.line, hover.range.end),
                    )
                }),
                brackets,
                fills,
                gutter,
                line_highlight,
                PaintColors {
                    selection: theme.paint_color(color::EDITOR_SELECTION),
                    caret: theme.paint_color(color::EDITOR_CURSOR),
                    marked_text: theme.paint_color(color::EDITOR_MARKED_TEXT),
                    bracket_match: theme.paint_color(color::EDITOR_BRACKET_MATCH),
                    line_highlight: theme.paint_color(color::EDITOR_LINE_HIGHLIGHT),
                    ruler: theme.paint_color(color::EDITOR_RULER),
                    whitespace: theme.paint_color(color::EDITOR_WHITESPACE),
                    trailing: theme.paint_color(color::EDITOR_WHITESPACE_TRAILING),
                    fold_placeholder: theme.paint_color(color::EDITOR_FOLD_PLACEHOLDER),
                    virtual_text_background: theme
                        .paint_color(color::EDITOR_VIRTUAL_TEXT_BACKGROUND),
                    scrollbar: theme.paint_color(color::SCROLLBAR_THUMB),
                },
                view.focus.clone(),
                self.entity.clone(),
                (blocks, gaps),
            )
        };

        // Record the painted bounds for pointer hit testing. No notify: this
        // must not trigger a re-render.
        let full_bounds = bounds;
        let bounds = self.entity.update(cx, |view, cx| {
            // Popovers and zones place and size themselves against the
            // bounds, so a change of size draws another frame for them to
            // follow it. A notify during paint schedules none.
            let resized = view.bounds.size != full_bounds.size;
            view.bounds = full_bounds;
            if resized
                && (!view.editor.read(cx).popovers().popovers().is_empty()
                    || !view.editor.read(cx).zones().zones().is_empty())
            {
                window.request_animation_frame();
            }
            #[cfg(test)]
            {
                view.paint_count += 1;
            }
            view.text_bounds()
        });

        // Register the IME input handler. `handle_input` self-gates on
        // focus — it only registers if `focus_handle.is_focused(window)`,
        // so calling it unconditionally is safe. Must be called during
        // paint (debug_assert_paint). `ElementInputHandler` wraps our
        // `EntityInputHandler` impl and forwards all calls through
        // `entity.update`.
        if focus_handle.is_focused(window) {
            window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity), cx);
        }

        let font_size = px(metrics.font_size);
        let line_height = px(metrics.line_height);
        let focused = focus_handle.is_focused(window);
        let top = |row: usize| bounds.origin.y + px(row as f32 * metrics.line_height) - px(scroll);

        // Clip to viewport so paint below the last line / outside horizontal
        // extent doesn't bleed into neighbouring panes.
        let mask = Some(ContentMask { bounds });
        let pane_w = bounds.size.width;
        let widest = window.with_content_mask(mask, |window| {
            // Shape each visible non-empty row once and reuse the
            // `ShapedLine` for every highlight and the text, so we don't pay
            // for shaping twice per frame. The x offset is where the row's
            // text starts: its continuation indent, right-aligned for RTL
            // rows, after horizontal scroll.
            let shaped: Vec<(&PaintRow, Option<ShapedLine>, Pixels)> = vis
                .iter()
                .map(|row| {
                    let shaped = (!row.shown.shown.is_empty()).then(|| {
                        shape_editor_line(
                            window,
                            SharedString::from(row.shown.shown.clone()),
                            font_size,
                            &row.shown.runs,
                            tab_size,
                        )
                    });
                    let width = shaped.as_ref().map_or(px(0.), |shaped| shaped.width);
                    let rtl = if is_rtl_line(&row.shown.shown) {
                        (pane_w - width).max(px(0.))
                    } else {
                        px(0.)
                    };
                    (
                        row,
                        shaped,
                        px(row.row.indent as f32 * cell_width) + rtl - px(scroll_x),
                    )
                })
                .collect();
            // The x of byte `col` of a row's line, from the row's text start:
            // before the inline text there, or `past` it.
            let x_at = |row: &PaintRow, shaped: &Option<ShapedLine>, col: usize, past: bool| {
                let range = &row.row.range;
                shaped.as_ref().map_or(px(0.), |shaped| {
                    x_for_index_dir(
                        shaped,
                        row.shown
                            .index(col.clamp(range.start, range.end) - range.start, past),
                        &row.shown.shown,
                        tab_size,
                    )
                })
            };
            // The x extent in the pane of the part of `start..end` a row
            // shows: from where it begins, or the pane's edge when it began
            // on an earlier row, to where it ends, or the other edge when it
            // continues. Right-to-left rows mirror the edges.
            let span = |(row, shaped, x_off): &(&PaintRow, Option<ShapedLine>, Pixels),
                        start: (usize, usize),
                        end: (usize, usize)| {
                let (begins, ends) = row.row.span(start, end)?;
                let at = |past| move |col| *x_off + x_at(row, shaped, col, past);
                let (lo, hi) = if is_rtl_line(&row.shown.shown) {
                    (
                        ends.map_or(px(0.), at(false)),
                        begins.map_or(pane_w, at(true)),
                    )
                } else {
                    (
                        begins.map_or(px(0.), at(true)),
                        ends.map_or(pane_w, at(false)),
                    )
                };
                Some((lo.min(hi), lo.max(hi)))
            };

            // The cursor line's background, behind everything else.
            if let Some(rows) = &line_highlight {
                let rect = Bounds {
                    origin: point(bounds.origin.x, top(rows.start)),
                    size: size(pane_w, line_height * rows.len() as f32),
                };
                window.paint_quad(fill(rect, colors.line_highlight));
            }

            // The rulers' vertical guides, behind the text.
            for x in &rulers {
                if *x >= px(0.) && *x < pane_w {
                    let rect = Bounds {
                        origin: point(bounds.origin.x + *x, bounds.origin.y),
                        size: size(px(1.), bounds.size.height),
                    };
                    window.paint_quad(fill(rect, colors.ruler));
                }
            }

            // Inline text's background, behind everything the text has. Its
            // text paints with the row's.
            let mut virtual_texts = Vec::new();
            for (row, s, x_off) in &shaped {
                let Some(s) = s else { continue };
                for inlay in &row.shown.inlays {
                    let x0 = x_for_index_dir(s, inlay.range.start, &row.shown.shown, tab_size);
                    let x1 = x_for_index_dir(s, inlay.range.end, &row.shown.shown, tab_size);
                    let shown = Bounds {
                        origin: point(bounds.origin.x + *x_off + x0.min(x1), top(row.row.index)),
                        size: size((x1 - x0).abs(), line_height),
                    };
                    // A chip a little shorter than the row, like the fold
                    // placeholder's.
                    let chip = Bounds {
                        origin: shown.origin + point(px(0.), px(2.)),
                        size: shown.size - size(px(0.), px(4.)),
                    };
                    window.paint_quad(
                        fill(chip, colors.virtual_text_background)
                            .corner_radii(px(3. * metrics.scale())),
                    );
                    virtual_texts.push((shown, row.row.line, inlay.index));
                }
            }

            // Decoration backgrounds: line bands across the text area, then
            // spans behind the decorated text of each row.
            for (position, columns, color) in &fills {
                let (row, s, x_off) = &shaped[*position];
                let (lo, hi) = match columns {
                    None => (px(0.), pane_w),
                    Some(columns) => {
                        let x0 = x_at(row, s, columns.start, true);
                        let x1 = x_at(row, s, columns.end, false);
                        (*x_off + x0.min(x1), *x_off + x0.max(x1))
                    }
                };
                let rect = Bounds {
                    origin: point(bounds.origin.x + lo, top(row.row.index)),
                    size: size(hi - lo, line_height),
                };
                window.paint_quad(fill(rect, *color));
            }

            // Block rows: their bands, then their text, which stays clear of
            // the selection, the caret, and every decoration.
            let block_text: Vec<_> = blocks
                .iter()
                .map(|block| {
                    if let Some(color) = block.band {
                        let rect = Bounds {
                            origin: point(bounds.origin.x, top(block.index)),
                            size: size(pane_w, line_height),
                        };
                        window.paint_quad(fill(rect, color));
                    }
                    let shaped = (!block.text.is_empty()).then(|| {
                        shape_editor_line(
                            window,
                            SharedString::from(block.text.clone()),
                            font_size,
                            &block.runs,
                            tab_size,
                        )
                    });
                    let x = px(block.indent as f32 * cell_width) - px(scroll_x);
                    if let Some(shaped) = &shaped {
                        for (range, color) in &block.marks {
                            let x0 = x_for_index_dir(shaped, range.start, &block.text, tab_size);
                            let x1 = x_for_index_dir(shaped, range.end, &block.text, tab_size);
                            let rect = Bounds {
                                origin: point(bounds.origin.x + x + x0, top(block.index)),
                                size: size(x1 - x0, line_height),
                            };
                            window.paint_quad(fill(rect, *color));
                        }
                    }
                    (block.index, shaped, x)
                })
                .collect();

            // Selection highlight, painted BEHIND the text: the selected span
            // of each row, reaching the pane's edges where the selection
            // continues, so it reads as contiguous across rows and blank
            // lines.
            if let Some((start, end)) = selection {
                for entry in &shaped {
                    if let Some((lo, hi)) = span(entry, start, end) {
                        let rect = Bounds {
                            origin: point(bounds.origin.x + lo, top(entry.0.row.index)),
                            size: size(hi - lo, line_height),
                        };
                        window.paint_quad(fill(rect, colors.selection));
                    }
                }
            }

            // Matched brackets, behind the text.
            for (line, start, end) in &brackets {
                let Some((row, s, x_off)) = shaped
                    .iter()
                    .find(|(row, ..)| row.row.holds((*line, *start)))
                else {
                    continue;
                };
                let x0 = x_at(row, s, *start, true);
                let x1 = x_at(row, s, *end, false);
                let (lo, hi) = (x0.min(x1), x0.max(x1));
                let rect = Bounds {
                    origin: point(bounds.origin.x + *x_off + lo, top(row.row.index)),
                    size: size(hi - lo, line_height),
                };
                window.paint_quad(fill(rect, colors.bracket_match));
            }

            // Whitespace markers, behind the text: a dot centered in each
            // space's cell and an arrow centered in each tab's width.
            if blocks.iter().any(|b| !b.whitespace.is_empty())
                || shaped.iter().any(|(row, ..)| !row.marks.is_empty())
            {
                let glyph = |window: &mut Window, text: &'static str, color: Hsla| {
                    let run = TextRun {
                        len: text.len(),
                        font: base_font.clone(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    window
                        .text_system()
                        .shape_line(text.into(), font_size, &[run], None)
                };
                let glyphs = [colors.whitespace, colors.trailing]
                    .map(|color| [glyph(window, "·", color), glyph(window, "→", color)]);
                // Trailing characters also get a faint background.
                let mut mark = |window: &mut Window,
                                mark: &WhitespaceMark,
                                x0: Pixels,
                                x1: Pixels,
                                row: usize| {
                    let glyph = &glyphs[usize::from(mark.trailing)][match mark.kind {
                        WhitespaceKind::Space => 0,
                        WhitespaceKind::Tab => 1,
                    }];
                    if mark.trailing {
                        let rect = Bounds {
                            origin: point(bounds.origin.x + x0, top(row)),
                            size: size(x1 - x0, line_height),
                        };
                        window.paint_quad(fill(rect, colors.trailing.opacity(0.2)));
                    }
                    let origin = point(bounds.origin.x + (x0 + x1 - glyph.width) / 2., top(row));
                    let _ = glyph.paint(origin, line_height, TextAlign::Left, None, window, cx);
                };
                for (row, s, x_off) in &shaped {
                    for m in &row.marks {
                        let x0 = *x_off + x_at(row, s, m.range.start, true);
                        let x1 = *x_off + x_at(row, s, m.range.end, false);
                        mark(window, m, x0, x1, row.row.index);
                    }
                }
                for (block, (_, s, x_off)) in blocks.iter().zip(&block_text) {
                    let Some(s) = s else { continue };
                    for m in &block.whitespace {
                        let x0 = *x_off + x_for_index_dir(s, m.range.start, &block.text, tab_size);
                        let x1 = *x_off + x_for_index_dir(s, m.range.end, &block.text, tab_size);
                        mark(window, m, x0, x1, block.index);
                    }
                }
            }

            for (index, s, x_off) in &block_text {
                if let Some(s) = s {
                    let origin = point(bounds.origin.x + *x_off, top(*index));
                    let _ = s.paint(origin, line_height, TextAlign::Left, None, window, cx);
                }
            }

            // Text, reusing the shaped rows from above.
            for (row, s, x_off) in &shaped {
                if let Some(s) = s {
                    let origin = point(bounds.origin.x + *x_off, top(row.row.index));
                    let _ = s.paint(origin, line_height, TextAlign::Left, None, window, cx);
                }
            }

            // The placeholder after a collapsed fold's first line, then the
            // row's virtual texts.
            let mut placeholders = Vec::new();
            let gap = px(cell_width);
            for (row, s, x_off) in &shaped {
                let mut end = bounds.origin.x + *x_off + s.as_ref().map_or(px(0.), |s| s.width);
                if row.folded {
                    let label = SharedString::from("…");
                    let run = TextRun {
                        len: label.len(),
                        font: base_font.clone(),
                        color: colors.fold_placeholder,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let glyph = window
                        .text_system()
                        .shape_line(label, font_size, &[run], None);
                    let pad = px(4.);
                    let left = end + pad;
                    let rect = Bounds {
                        origin: point(left, top(row.row.index) + px(2.)),
                        size: size(glyph.width + pad * 2., line_height - px(4.)),
                    };
                    placeholders.push((rect, row.row.line));
                    window.paint_quad(fill(rect, colors.fold_placeholder.opacity(0.2)));
                    let _ = glyph.paint(
                        point(left + pad, top(row.row.index)),
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                    end = rect.right();
                }

                // End-of-line texts follow the content a cell apart;
                // right-aligned ones end at the text area's edge, or follow
                // them when the content reaches that far.
                let mut paint_text =
                    |window: &mut Window, index: usize, x: Pixels, text: &ShapedLine| {
                        let origin = point(x, top(row.row.index));
                        virtual_texts.push((
                            Bounds {
                                origin,
                                size: size(text.width, line_height),
                            },
                            row.row.line,
                            index,
                        ));
                        let _ = text.paint(origin, line_height, TextAlign::Left, None, window, cx);
                    };
                let mut right_aligned = Vec::new();
                for (index, text) in row.virtual_texts.iter().enumerate() {
                    let shaped = shape_editor_line(
                        window,
                        text.text.clone(),
                        font_size,
                        &text.runs,
                        tab_size,
                    );
                    match text.placement {
                        VirtualTextPlacement::EndOfLine => {
                            paint_text(window, index, end + gap, &shaped);
                            end += gap + shaped.width;
                        }
                        VirtualTextPlacement::RightAligned => right_aligned.push((index, shaped)),
                        // Inline text paints among the row's text.
                        VirtualTextPlacement::Before | VirtualTextPlacement::After => {}
                    }
                }
                if !right_aligned.is_empty() {
                    let width = right_aligned
                        .iter()
                        .map(|(_, shaped)| shaped.width + gap)
                        .sum::<Pixels>()
                        - gap;
                    let mut x = (bounds.right() - px(WRAP_MARGIN) - width).max(end + gap);
                    for (index, shaped) in &right_aligned {
                        paint_text(window, *index, x, shaped);
                        x += shaped.width + gap;
                    }
                }
            }

            self.entity.update(cx, |view, cx| {
                view.fold_placeholders = placeholders;
                if view.virtual_text_bounds != virtual_texts {
                    view.virtual_text_bounds = virtual_texts;
                    // Their hover cells are built at render.
                    cx.notify();
                }
            });

            // The rows of hidden folds: a band, the reveal buttons, and the
            // label.
            for gap in &gaps {
                let row = Bounds {
                    origin: point(bounds.origin.x, top(gap.index)),
                    size: size(pane_w, line_height),
                };
                window.paint_quad(fill(row, colors.fold_placeholder.opacity(0.12)));
                let scale = metrics.scale();
                let icon = px(gap_icon_size(metrics.line_height, scale));
                for button in gap_buttons(
                    &gap.lines,
                    gap.line_count,
                    metrics.line_height,
                    cell_width,
                    scale,
                ) {
                    let left = bounds.origin.x + px(button.x.start + gap_padding(scale));
                    if let Some(name) = button.icon {
                        if let Some(svg) = crate::app::icons::icon_svg(name, cx) {
                            let _ = window.paint_svg(
                                Bounds {
                                    origin: point(left, top(gap.index) + (line_height - icon) / 2.),
                                    size: size(icon, icon),
                                },
                                name.into(),
                                Some(&svg),
                                TransformationMatrix::unit(),
                                colors.fold_placeholder,
                                cx,
                            );
                        }
                        continue;
                    }
                    let label = SharedString::from(gap_label(&gap.lines));
                    let run = TextRun {
                        len: label.len(),
                        font: base_font.clone(),
                        color: colors.fold_placeholder,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let glyphs = window
                        .text_system()
                        .shape_line(label, font_size, &[run], None);
                    let _ = glyphs.paint(
                        point(left, top(gap.index)),
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }

            // The hint an empty editor shows.
            if let Some(hint) = placeholder {
                let run = TextRun {
                    len: hint.len(),
                    font: base_font.clone(),
                    color: theme(cx).paint_color(color::TEXT_MUTED),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window
                    .text_system()
                    .shape_line(hint, font_size, &[run], None);
                let _ = shaped.paint(
                    point(bounds.origin.x - px(scroll_x), top(0)),
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }

            // IME preedit (marked text) underline: a bar at the bottom of the
            // marked span of each row, partitioned like the selection.
            if let Some((start, end)) = marked {
                let underline_h = px(1.5);
                for entry in &shaped {
                    if let Some((lo, hi)) = span(entry, start, end) {
                        let rect = Bounds {
                            origin: point(
                                bounds.origin.x + lo,
                                top(entry.0.row.index) + line_height - underline_h,
                            ),
                            size: size((hi - lo).max(px(2.)), underline_h),
                        };
                        window.paint_quad(fill(rect, colors.marked_text));
                    }
                }
            }

            // The URL under the pointer while the link modifier is held.
            if let Some((start, end)) = link {
                let underline_h = px(1.);
                for entry in &shaped {
                    if let Some((lo, hi)) = span(entry, start, end) {
                        let rect = Bounds {
                            origin: point(
                                bounds.origin.x + lo,
                                top(entry.0.row.index) + line_height - underline_h,
                            ),
                            size: size(hi - lo, underline_h),
                        };
                        window.paint_quad(fill(rect, colors.caret));
                    }
                }
            }

            // Caret, painted only when the editor holds window focus AND
            // there is no active selection (macOS hides the caret while a
            // selection is drag-held). `caret` is `None` during the hidden
            // half of a blink.
            if focused
                && selection.is_none()
                && let Some((line_ix, col, shape)) = caret
                && let Some((row, s, x_off)) = shaped
                    .iter()
                    .find(|(row, ..)| row.row.holds((line_ix, col)))
            {
                // A bar shows before inline text at the caret; a block or
                // an underline covers the character under the caret, past
                // it, and spans to the next grapheme boundary. Past the
                // line's end there is none, so it is half the line height.
                let bar_x = x_at(row, s, col, false);
                let cell_x = x_at(row, s, col, true);
                let cell_w = row
                    .shown
                    .text
                    .get(col - row.row.range.start..)
                    .and_then(|rest| rest.graphemes(true).next())
                    .map(|grapheme| (x_at(row, s, col + grapheme.len(), false) - cell_x).abs())
                    .filter(|width| *width > px(0.))
                    .unwrap_or(line_height / 2.);
                let top = top(row.row.index);
                let left = bounds.origin.x + *x_off;
                let (origin, extent) = match shape {
                    CaretShape::Bar => (point(left + bar_x, top), size(px(2.), line_height)),
                    // Translucent, so the character stays legible beneath.
                    CaretShape::Block => (point(left + cell_x, top), size(cell_w, line_height)),
                    CaretShape::Underline => (
                        point(left + cell_x, top + line_height - px(2.)),
                        size(cell_w, px(2.)),
                    ),
                };
                let color = match shape {
                    CaretShape::Block => colors.caret.opacity(0.5),
                    _ => colors.caret,
                };
                window.paint_quad(fill(
                    Bounds {
                        origin,
                        size: extent,
                    },
                    color,
                ));
            }

            shaped
                .iter()
                .filter_map(|(_, s, _)| s.as_ref().map(|s| f32::from(s.width)))
                .fold(0., f32::max)
        });

        // The gutter, beside the text area rather than over it.
        let gutter_bounds = Bounds {
            origin: full_bounds.origin,
            size: size(
                px(gutter.layout.width).min(full_bounds.size.width),
                full_bounds.size.height,
            ),
        };
        if gutter.layout.width > 0. {
            window.with_content_mask(
                Some(ContentMask {
                    bounds: gutter_bounds,
                }),
                |window| {
                    window.paint_quad(fill(gutter_bounds, gutter.background));
                    for (row, color) in &gutter.markers {
                        let side = px(7. * metrics.scale());
                        let marker_bounds = Bounds {
                            origin: point(
                                gutter_bounds.origin.x + px(4. * metrics.scale()),
                                top(*row) + (line_height - side) / 2.,
                            ),
                            size: size(side, side),
                        };
                        window.paint_quad(fill(marker_bounds, *color));
                    }
                    let lane = Bounds {
                        origin: point(
                            gutter_bounds.origin.x + px(gutter.layout.markers_width),
                            gutter_bounds.origin.y,
                        ),
                        size: size(
                            px(gutter.layout.annotations_end - gutter.layout.markers_width),
                            gutter_bounds.size.height,
                        ),
                    };
                    for run in &gutter.annotations {
                        if let Some(background) = run.background {
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(lane.origin.x, top(run.span.start)),
                                    size: size(
                                        lane.size.width,
                                        line_height * run.span.len() as f32,
                                    ),
                                },
                                background,
                            ));
                        }
                    }
                    window.with_content_mask(Some(ContentMask { bounds: lane }), |window| {
                        for run in &gutter.annotations {
                            let row = run.text_row;
                            let text_run = TextRun {
                                len: run.text.len(),
                                font: base_font.clone(),
                                color: run.color,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let shaped = window.text_system().shape_line(
                                run.text.clone(),
                                font_size,
                                &[text_run],
                                None,
                            );
                            let origin = point(
                                lane.origin.x
                                    + px(gutter::ANNOTATION_PADDING / 2. * metrics.scale()),
                                top(row),
                            );
                            let _ = shaped.paint(
                                origin,
                                line_height,
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    });
                    let bar_x = gutter_bounds.origin.x
                        + px((gutter.layout.bars_start + 3. * metrics.scale()).max(0.));
                    for (span, color) in &gutter.bars {
                        let bar_bounds = Bounds {
                            origin: point(bar_x, top(span.start)),
                            size: size(px(3. * metrics.scale()), line_height * span.len() as f32),
                        };
                        window.paint_quad(fill(bar_bounds, *color));
                    }
                    for (row, below, color) in &gutter.wedges {
                        // A wedge points at the boundary above its row, or at
                        // the end of the text below it.
                        let edge = top(*row) + if *below { line_height } else { px(0.) };
                        let half = px(3. * metrics.scale());
                        let mut path = PathBuilder::fill();
                        path.move_to(point(bar_x, edge - half));
                        path.line_to(point(bar_x + px(5. * metrics.scale()), edge));
                        path.line_to(point(bar_x, edge + half));
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, *color);
                        }
                    }
                    for (row, collapsed) in &gutter.folds {
                        let half = px(3. * metrics.scale());
                        let center = point(
                            gutter_bounds.origin.x + px(gutter.layout.folds_center()),
                            top(*row) + line_height / 2.,
                        );
                        let mut path = PathBuilder::stroke(px(1.5 * metrics.scale()));
                        if *collapsed {
                            path.move_to(point(center.x - half / 2., center.y - half));
                            path.line_to(point(center.x + half / 2., center.y));
                            path.line_to(point(center.x - half / 2., center.y + half));
                        } else {
                            path.move_to(point(center.x - half, center.y - half / 2.));
                            path.line_to(point(center.x, center.y + half / 2.));
                            path.line_to(point(center.x + half, center.y - half / 2.));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(
                                path,
                                if *collapsed {
                                    gutter.active_number
                                } else {
                                    gutter.number
                                },
                            );
                        }
                    }
                    for (row, label, active) in &gutter.numbers {
                        let run = TextRun {
                            len: label.len(),
                            font: base_font.clone(),
                            color: if *active {
                                gutter.active_number
                            } else {
                                gutter.number
                            },
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let shaped =
                            window
                                .text_system()
                                .shape_line(label.clone(), font_size, &[run], None);
                        let origin = point(
                            gutter_bounds.origin.x + px(gutter.layout.numbers_end) - shaped.width,
                            top(*row),
                        );
                        let _ =
                            shaped.paint(origin, line_height, TextAlign::Left, None, window, cx);
                    }
                },
            );
        }
        self.entity.update(cx, |view, _| {
            view.max_line_width = view.max_line_width.max(widest);
        });

        // The scrollbar overlays sit at the pane's right and bottom edges,
        // outside the content mask, so they show wherever the content has
        // scrolled.
        let viewport_h = f32::from(bounds.size.height);
        self.entity.update(cx, |view, cx| {
            // Wrapped text never scrolls sideways.
            let (scroll_x, wrapped) = {
                let editor = view.editor.read(cx);
                (editor.scroll_x(), editor.wrap().width().is_some())
            };
            let text = view.text_bounds();
            view.scrollbars = vec![
                (
                    Axis::Vertical,
                    bounds,
                    Scroll {
                        offset: scroll.max(0.),
                        total: scroll_max + viewport_h,
                        visible: viewport_h,
                    },
                ),
                (
                    Axis::Horizontal,
                    text,
                    Scroll {
                        offset: scroll_x,
                        total: if wrapped {
                            0.
                        } else {
                            view.max_line_width + 2.
                        },
                        visible: f32::from(text.size.width),
                    },
                ),
            ];
            for &(axis, bounds, scroll) in &view.scrollbars {
                let active = view.scrollbar_drag.map(|drag| drag.axis) == Some(axis)
                    || view.scrollbar_hover == Some(axis);
                paint_track(window, cx, axis, bounds, scroll, active, colors.scrollbar);
                if active || hovered(axis, bounds, scroll, window.mouse_position(), cx) {
                    window.set_cursor_style(CursorStyle::Arrow, &hitboxes.text);
                }
            }
        });
    }
}
pub(super) type EditorPaintState = (
    f32,
    f32,
    Vec<PaintRow>,
    usize,
    Option<(usize, usize, CaretShape)>,
    Option<((usize, usize), (usize, usize))>,
    Option<((usize, usize), (usize, usize))>,
    Option<((usize, usize), (usize, usize))>,
    Vec<(usize, usize, usize)>,
    Vec<(usize, Option<Range<usize>>, Hsla)>,
    GutterPaint,
    Option<Range<usize>>,
    PaintColors,
    FocusHandle,
    Entity<EditorView>,
    (Vec<BlockPaint>, Vec<GapPaint>),
);

/// One visible row's text and runs, copied out for one paint.
pub(super) struct PaintRow {
    row: Row,
    /// The whitespace characters to mark, as byte ranges of the line.
    marks: Vec<WhitespaceMark>,
    shown: ShownRow,
    /// Whether the row ends the first line of a collapsed fold.
    folded: bool,
    /// The virtual texts after the row, on a line's last row.
    virtual_texts: Vec<VirtualTextPaint>,
}

/// One visible block row's text and runs, copied out for one paint.
pub(super) struct BlockPaint {
    /// The document row it paints at.
    pub(super) index: usize,
    pub(super) text: String,
    pub(super) runs: Vec<TextRun>,
    pub(super) indent: usize,
    /// The color banding the row.
    pub(super) band: Option<Hsla>,
    /// The colored backgrounds behind parts of the text, as byte ranges of it.
    pub(super) marks: Vec<(Range<usize>, Hsla)>,
    /// The whitespace characters to mark, as byte ranges of the text.
    pub(super) whitespace: Vec<WhitespaceMark>,
}

/// Pointer regions inserted before paint: the text area and each visible
/// marker that runs a command.
pub(super) struct EditorHitboxes {
    text: Hitbox,
    markers: Vec<Hitbox>,
}

/// The gutter's lanes and visible content, copied out for one paint.
pub(super) struct GutterPaint {
    layout: GutterLayout,
    /// The row of each visible line number, its label, and whether it is
    /// the cursor's line.
    numbers: Vec<(usize, SharedString, bool)>,
    /// The row of each visible fold chevron, and whether its fold is collapsed.
    folds: Vec<(usize, bool)>,
    /// The row and color of each visible marker.
    markers: Vec<(usize, Hsla)>,
    /// The visible runs of the annotation lane.
    annotations: Vec<AnnotationPaint>,
    /// The visible rows and color of each change bar.
    bars: Vec<(Range<usize>, Hsla)>,
    /// The row, whether it points below the row, and color of each visible
    /// deletion wedge.
    wedges: Vec<(usize, bool, Hsla)>,
    background: Hsla,
    number: Hsla,
    active_number: Hsla,
}

/// One visible annotation run of the gutter.
pub(super) struct AnnotationPaint {
    /// The visible rows the run fills.
    span: Range<usize>,
    /// The row that shows the text: the first fully visible row of the run.
    text_row: usize,
    text: SharedString,
    color: Hsla,
    background: Option<Hsla>,
}

/// Theme colors copied out for one paint.
pub(super) struct PaintColors {
    selection: Hsla,
    caret: Hsla,
    marked_text: Hsla,
    bracket_match: Hsla,
    line_highlight: Hsla,
    ruler: Hsla,
    whitespace: Hsla,
    trailing: Hsla,
    fold_placeholder: Hsla,
    virtual_text_background: Hsla,
    scrollbar: Hsla,
}
