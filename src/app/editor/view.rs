//! The view that renders an [`Editor`] and forwards pointer and platform
//! text input to it.

use super::breadcrumbs::BreadcrumbSymbols;
use super::*;
use crate::app::scrollbar::{self, Axis, Scroll};
use crate::app::terminal::links::FileLocation;
use knot_model::file_links::FileLink;
use std::rc::Rc;

/// A link in a document line, as the byte range of the line that spells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LinkHover {
    pub(super) line: usize,
    pub(super) range: Range<usize>,
    pub(super) target: HoverTarget,
}

/// What following a hovered link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum HoverTarget {
    Url(String),
    /// The existing files a written location names, at its position.
    Files(Vec<FileLocation>),
}

/// The file location under the pointer and the files it names, once
/// resolved, for the text it was found in.
pub(super) struct FileHover {
    pub(super) line: usize,
    pub(super) revision: u64,
    pub(super) link: FileLink,
    /// None while resolving in the background.
    pub(super) locations: Option<Vec<FileLocation>>,
    pub(super) _task: Task<()>,
}

/// Opens a file link's locations from the window shown in the native
/// window, or lists several under the anchor to choose from.
pub(crate) type EditorFileOpener =
    Rc<dyn Fn(AnyWindowHandle, &[FileLocation], Bounds<Pixels>, &mut App)>;

pub struct EditorView {
    pub(super) element_id: usize,
    pub(super) rendering: EditorRenderingOptions,
    pub(super) editor: Entity<Editor>,
    /// The editor's model, which never changes.
    pub(super) model: Entity<Buffer>,
    /// Text size and line height from the settings in the editor's scope.
    pub(super) metrics: EditorMetrics,
    /// The regular-style font the view draws with, from `font.*` in its scope.
    pub(super) font: Font,
    /// The scale factor of the window the view last painted in, which
    /// rounds the line height to physical pixels.
    pub(super) scale_factor: f32,
    /// Width of one monospace cell, which wrapping measures rows in.
    pub(super) cell_width: f32,
    /// Widest line width shaped since the text last changed. Bounds horizontal
    /// scrolling without shaping lines that were never displayed.
    pub(super) max_line_width: f32,
    /// The model revision `max_line_width` was measured at.
    pub(super) measured_revision: u64,
    /// The gutter's lanes as of the last paint.
    pub(super) gutter: GutterLayout,
    /// Whether the pointer is over the gutter, which shows fold chevrons.
    pub(super) gutter_hovered: bool,
    /// The painted bounds of each fold placeholder, with its line.
    pub(super) fold_placeholders: Vec<(Bounds<Pixels>, usize)>,
    /// The painted bounds of each virtual text, with its line and its index
    /// among the line's texts.
    pub(super) virtual_text_bounds: Vec<(Bounds<Pixels>, usize, usize)>,
    /// Syntax highlights of the visible lines and some overscan, shared by
    /// painting and the caret, hit-testing, and IME geometry on those lines.
    pub(super) syntax_cache: RefCell<Option<SyntaxCache>>,
    /// Last measured editor pane bounds; written by the element during paint
    /// and read by the pointer handlers to map a position to a caret.
    pub(super) bounds: Bounds<Pixels>,
    /// Each scrollbar as of the last paint: its axis, the bounds it runs
    /// along, and what it shows.
    pub(super) scrollbars: Vec<(Axis, Bounds<Pixels>, Scroll)>,
    /// The scrollbar under the pointer, which shows stronger.
    pub(super) scrollbar_hover: Option<Axis>,
    /// The thumb being dragged, from mouse-down to mouse-up.
    pub(super) scrollbar_drag: Option<scrollbar::Drag>,
    /// What a drag with the left button held extends from, from mouse-down
    /// to mouse-up.
    pub(super) drag_anchor: Option<DragAnchor>,
    /// An action-region press owns the gesture through mouse-up; pointer
    /// jitter must not turn it into a text drag from the old caret.
    pub(super) suppress_drag_selection: bool,
    /// The line whose line action a plain click pressed, which mouse-up runs
    /// unless the press became a selection.
    pub(super) pressed_line_action: Option<usize>,
    /// The link under the pointer while the link modifier is held.
    pub(super) link_hover: Option<LinkHover>,
    /// The file location under the pointer while the link modifier is held.
    pub(super) file_hover: Option<FileHover>,
    /// Muted text shown while the buffer is empty.
    pub(super) placeholder: Option<SharedString>,
    /// Whether the view shows the end of the text after each change of it.
    pub(super) follow: bool,
    /// What opens a URL; tests replace it.
    pub(super) open_link: crate::app::link_open::LinkOpener,
    /// What opens file locations; tests replace it.
    pub(super) open_files: EditorFileOpener,
    pub(super) caret_blink: CaretBlink,
    pub(super) focus: FocusHandle,
    /// The bar field this view had the window focus as of the last render.
    pub(super) focused_field: Option<FocusHandle>,
    pub(super) history_was_focused: bool,
    /// The roots of the window presenting this editor, which its breadcrumb
    /// strip is relative to; `None` for an editor with no strip.
    pub(super) workspace_roots: Option<Vec<knot_model::resource::ResourceUri>>,
    /// Where each breadcrumb segment of the last layout sits in the window,
    /// by its index in the strip.
    pub(super) breadcrumb_bounds: std::rc::Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    /// The symbols the strip shows around the caret, and the version of the
    /// text they describe. They stay until newer ones are read.
    pub(super) breadcrumb_symbols: BreadcrumbSymbols,
    #[cfg(test)]
    pub(super) paint_count: u64,
    _editor_subscription: Subscription,
    _settings_subscription: Subscription,
    _zoom_subscription: Subscription,
}

impl EditorView {
    /// Build a view of a new editor over `model`.
    pub fn new(model: Entity<Buffer>, cx: &mut Context<Self>) -> Self {
        Self::with_rendering(
            model,
            0,
            EditorRenderingOptions::default(),
            EDITOR_KEY_CONTEXT,
            cx,
        )
    }

    fn with_rendering(
        model: Entity<Buffer>,
        element_id: usize,
        rendering: EditorRenderingOptions,
        kind: impl Into<Arc<str>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| Editor::new(model.clone(), kind, cx));
        let editor_subscription = cx.observe(&editor, |this, _, cx| {
            let revision = this.model.read(cx).revision();
            if this.measured_revision != revision {
                this.measured_revision = revision;
                this.max_line_width = 0.;
                // The links found in the old text no longer describe it.
                this.link_hover = None;
                this.file_hover = None;
                if this.follow {
                    this.show_end(cx);
                }
            }
            this.refresh_breadcrumb_symbols(cx);
            cx.notify();
        });
        // Settings resolve during layout, so any change only needs a repaint
        // once the metrics follow it.
        let settings_subscription = cx.observe_global::<ApplicationSettings>(|this, cx| {
            this.max_line_width = 0.;
            this.update_metrics(cx);
            cx.notify();
        });
        let zoom_subscription =
            cx.observe_global::<crate::app::zoom::ApplicationZoom>(|this, cx| {
                this.update_metrics(cx);
                cx.notify();
            });
        let measured_revision = model.read(cx).revision();
        let mut view = Self {
            element_id,
            rendering,
            editor,
            model,
            metrics: EditorMetrics {
                font_size: crate::app::typography::TEXT_SIZE,
                line_height: 0.,
            },
            scale_factor: 1.,
            font: crate::app::typography::font(&Default::default()),
            cell_width: 0.,
            max_line_width: 0.,
            measured_revision,
            gutter: GutterLayout::default(),
            gutter_hovered: false,
            fold_placeholders: Vec::new(),
            virtual_text_bounds: Vec::new(),
            syntax_cache: RefCell::default(),
            bounds: Bounds::default(),
            drag_anchor: None,
            scrollbars: Vec::new(),
            scrollbar_hover: None,
            scrollbar_drag: None,
            suppress_drag_selection: false,
            pressed_line_action: None,
            link_hover: None,
            file_hover: None,
            placeholder: None,
            follow: false,
            open_link: crate::app::link_open::browser_opener(),
            open_files: Rc::new(crate::app::product::KnotWindow::open_editor_files),
            caret_blink: CaretBlink::default(),
            focus: cx.focus_handle(),
            focused_field: None,
            history_was_focused: false,
            workspace_roots: None,
            breadcrumb_bounds: Default::default(),
            breadcrumb_symbols: BreadcrumbSymbols::default(),
            #[cfg(test)]
            paint_count: 0,
            _editor_subscription: editor_subscription,
            _settings_subscription: settings_subscription,
            _zoom_subscription: zoom_subscription,
        };
        view.update_metrics(cx);
        view
    }

    /// The editor this view renders.
    pub(crate) fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    pub(crate) fn model(&self) -> &Entity<Buffer> {
        &self.model
    }

    /// Show `placeholder` muted while the buffer is empty.
    pub(crate) fn set_placeholder(&mut self, placeholder: Option<String>, cx: &mut Context<Self>) {
        let placeholder = placeholder.map(SharedString::from);
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            cx.notify();
        }
    }

    /// Resolve the settings of the editor in the scope of the contributed
    /// view `view` that holds it.
    pub(crate) fn set_settings_view(&mut self, view: Option<String>, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.set_settings_view(view, cx));
        cx.notify();
    }

    /// Show the end of the text after each change of it.
    pub(crate) fn set_follow(&mut self, follow: bool) {
        self.follow = follow;
    }

    fn show_end(&mut self, cx: &mut Context<Self>) {
        let end = self.model.read(cx).len() as u64;
        self.editor.update(cx, |editor, cx| {
            editor.set_selection_checked(end, end, Reveal::Bottom, cx)
        });
    }

    /// The columns of the guides the view draws.
    pub(crate) fn ruler_columns(&self, cx: &App) -> Vec<usize> {
        let scope = self.editor.read(cx).settings_scope(self.model.read(cx), cx);
        settings::editor_rulers(&scope, cx)
    }

    /// Which whitespace the view marks.
    pub(crate) fn render_whitespace(&self, cx: &App) -> knot_model::editor::RenderWhitespace {
        let scope = self.editor.read(cx).settings_scope(self.model.read(cx), cx);
        settings::editor_render_whitespace(&scope, cx)
    }

    /// Where the guide of `column` is, from the text area's left edge, with
    /// the text scrolled `scroll_x` pixels.
    pub(super) fn ruler_x(&self, column: usize, scroll_x: f32) -> Pixels {
        px(column as f32 * self.cell_width - scroll_x)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    /// Whether the view shows its gutter of markers and line numbers, which
    /// a text field never does.
    pub(crate) fn shows_gutter(&self, cx: &App) -> bool {
        !self.rendering.framed && self.editor.read(cx).shows_gutter(cx)
    }

    /// Whether the view is as tall as its text, which stops scrolling at the
    /// last line.
    pub(crate) fn set_fits_text(&mut self, fits: bool, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.set_fits_text(fits);
            cx.notify();
        });
    }

    pub(crate) fn set_framed(&mut self, framed: bool, cx: &mut Context<Self>) {
        if self.rendering.framed != framed {
            self.rendering.framed = framed;
            cx.notify();
        }
    }

    /// Whether the editor draws as a text field.
    pub(crate) fn is_framed(&self) -> bool {
        self.rendering.framed
    }

    /// The height a text field adds around a framed editor's lines: its
    /// margins, the room above its text and as much below, and its border.
    pub(crate) fn frame_height(&self, cx: &App) -> f32 {
        use crate::app::design_system::text_field::{MARGIN_BOTTOM, MARGIN_TOP, PADDING_TOP};
        if !self.rendering.framed {
            return 0.;
        }
        (MARGIN_TOP + MARGIN_BOTTOM + 2. * PADDING_TOP) * crate::app::zoom::factor(cx) + 2.
    }

    /// The key contexts keys typed in the view resolve against: its editor's,
    /// and [`FIELD_KEY_CONTEXT`](knot_model::editor::FIELD_KEY_CONTEXT) while
    /// it draws as a text field.
    pub(crate) fn key_contexts(&self, cx: &App) -> Vec<String> {
        let mut contexts: Vec<String> = self
            .editor()
            .read(cx)
            .live_key_contexts(cx)
            .into_iter()
            .map(str::to_owned)
            .collect();
        if self.rendering.framed {
            contexts.push(knot_model::editor::FIELD_KEY_CONTEXT.to_owned());
        }
        contexts
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn interaction_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// The window y of the top of `line`'s first row as of the last paint,
    /// following the scroll since; a line past the last is at the end.
    pub(crate) fn line_top(&self, line: usize, cx: &App) -> Pixels {
        let editor = self.editor.read(cx);
        let row = editor.wrap().first_row(line) as f32;
        self.bounds.origin.y + px((row - editor.scroll_top()) * self.metrics.line_height)
    }

    /// The part of `bounds` that shows text: everything right of the gutter.
    pub(crate) fn text_bounds(&self) -> Bounds<Pixels> {
        let gutter = px(self.gutter.width).min(self.bounds.size.width);
        Bounds {
            origin: point(self.bounds.origin.x + gutter, self.bounds.origin.y),
            size: size(self.bounds.size.width - gutter, self.bounds.size.height),
        }
    }

    /// The caret's x position with the caret moved to `col` on the first line.
    #[cfg(test)]
    pub(crate) fn caret_x_at(&mut self, col: usize, window: &Window, cx: &mut App) -> Pixels {
        self.editor.update(cx, |editor, cx| {
            editor.place_for_test((0, col), (0, col), cx)
        });
        self.caret_x(self.editor.read(cx), window, cx)
    }

    /// Each text run on `line` as its length and underline color, as the
    /// view paints them.
    #[cfg(test)]
    pub(crate) fn underline_colors_for_test(
        &self,
        line: usize,
        cx: &App,
    ) -> Vec<(usize, Option<Hsla>)> {
        let editor = self.editor.read(cx);
        let text = line_text(self.model.read(cx), line);
        self.line_runs(editor, line, &text, cx)
            .into_iter()
            .map(|run| (run.len, run.underline.and_then(|underline| underline.color)))
            .collect()
    }

    /// Where a click lands on `line` in the marker lane, the bar lane, or the
    /// start of the text.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn click_point_for_test(&self, lane: Option<bool>, line: usize) -> Point<Pixels> {
        let x = match lane {
            Some(false) => 4.,
            Some(true) => self.gutter.bars_start + 2.,
            None => self.gutter.width + 2.,
        };
        point(
            self.bounds.origin.x + px(x),
            self.bounds.origin.y + px(line as f32 * self.metrics.line_height + 5.),
        )
    }

    /// Each gutter marker's line and color, as the view paints them.
    #[cfg(test)]
    pub(crate) fn gutter_colors_for_test(&self, cx: &App) -> Vec<(usize, Hsla)> {
        use crate::app::convert::ThemePaint as _;
        self.editor
            .read(cx)
            .gutter_markers()
            .iter()
            .map(|marker| (marker.line, theme(cx).paint_color(&marker.key)))
            .collect()
    }

    #[cfg(test)]
    /// Select a source byte range, reveal its caret, and transfer focus here.
    pub(crate) fn select_reveal_and_focus(
        &mut self,
        range: ByteRange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        self.editor.update(cx, |editor, cx| {
            editor.set_selection(
                range.start_byte_offset,
                range.end_byte_offset,
                Reveal::Nearest,
                cx,
            )
        });
    }

    /// Restart blinking with the caret shown when the caret, selection, text,
    /// or focus changed since the last render, and stop it while unfocused.
    pub(super) fn update_caret_blink(&mut self, focused: bool, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let key = focused.then_some((
            editor.caret().0,
            editor.caret().1,
            editor.has_selection(),
            editor.seen_revision(),
        ));
        if key == self.caret_blink.key {
            return;
        }
        self.caret_blink = CaretBlink {
            key,
            visible: true,
            _task: key.map(|_| {
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(CARET_BLINK_INTERVAL).await;
                        let toggled = this.update(cx, |view, cx| {
                            view.caret_blink.visible = !view.caret_blink.visible;
                            cx.notify();
                        });
                        if toggled.is_err() {
                            break;
                        }
                    }
                })
            }),
        };
    }
}

impl Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<EditorContributionAction> for EditorView {}
