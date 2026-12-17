//! The strip of path segments above the text of a file's editor.

use super::*;
use crate::app::convert::ThemePaint as _;
use crate::app::design_system;
use crate::app::prepaint::PrepaintExt as _;
use crate::app::zoom;
use knot_model::{
    breadcrumbs::{Segment, SymbolSegment, segments, symbol_chain},
    resource::ResourceUri,
    syntax::symbols::DocumentSymbol,
};
use knot_protocol::IconRef;
use std::{sync::Arc, time::Duration};

/// How long after the last change the strip waits before reading symbols.
const SYMBOLS_DEBOUNCE: Duration = Duration::from_millis(150);

/// The symbols of the text version the strip last read.
#[derive(Default)]
pub(super) struct BreadcrumbSymbols {
    version: Option<(u64, Option<u64>)>,
    symbols: Arc<[DocumentSymbol]>,
    task: Option<Task<()>>,
}

/// The home directory as a resource, which paths outside the workspace roots
/// start from when they are under it.
pub(crate) fn home() -> Option<&'static ResourceUri> {
    static HOME: std::sync::LazyLock<Option<ResourceUri>> = std::sync::LazyLock::new(|| {
        let home = directories::BaseDirs::new()?.home_dir().to_owned();
        url::Url::from_directory_path(home)
            .ok()
            .map(ResourceUri::from_url)
    });
    HOME.as_ref()
}

/// A request to open the dropdown of a breadcrumb segment in the window
/// holding the editor: from a click, or from a command.
#[derive(Clone)]
pub(crate) struct BreadcrumbClick {
    /// Every segment of the editor's path, outermost first.
    pub path: Vec<Segment>,
    /// The symbols around the caret, outermost first, after the path.
    pub symbols: Vec<SymbolSegment>,
    /// All the document's symbols, which the symbol segments index.
    pub symbol_tree: Arc<[DocumentSymbol]>,
    /// The segment, among the path and then the symbols, whose dropdown opens.
    pub index: usize,
    /// The file the editor shows.
    pub current: ResourceUri,
    /// Where each segment's dropdown is anchored in the window: below the
    /// segment, or at the top of the editor for one the strip does not show.
    pub anchors: Vec<Point<Pixels>>,
    pub window: AnyWindowHandle,
    pub focus: WeakFocusHandle,
}

impl EventEmitter<BreadcrumbClick> for EditorView {}

const SEPARATOR: &str = "›";
/// The space between a segment's icon and its label, at 100% zoom.
const ICON_GAP: f32 = 4.;
/// Padding on each side of a segment's label, at 100% zoom.
const SEGMENT_PADDING: f32 = 6.;
/// The text size of the strip and of its dropdowns, at 100% zoom.
pub(crate) const TEXT_SIZE: f32 = 12.;

impl EditorView {
    /// Show the path of the editor's file, relative to `roots`, above the
    /// text. Only editors a window's tabs present get a strip.
    pub(crate) fn set_workspace_roots(&mut self, roots: Vec<ResourceUri>, cx: &mut Context<Self>) {
        if self.workspace_roots.as_ref() != Some(&roots) {
            self.workspace_roots = Some(roots);
            self.refresh_breadcrumb_symbols(cx);
            cx.notify();
        }
    }

    /// Read the document's symbols after a short delay, unless the strip has
    /// the current ones or a read is already waiting.
    pub(super) fn refresh_breadcrumb_symbols(&mut self, cx: &mut Context<Self>) {
        if self.workspace_roots.is_none() || self.breadcrumb_symbols.task.is_some() {
            return;
        }
        let version = self.model.read(cx).symbols_version();
        if self.breadcrumb_symbols.version == Some(version) {
            return;
        }
        self.breadcrumb_symbols.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SYMBOLS_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                let model = this.model.read(cx);
                let version = model.symbols_version();
                this.breadcrumb_symbols.symbols = model.document_symbols();
                this.breadcrumb_symbols.version = Some(version);
                this.breadcrumb_symbols.task = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The symbols around the caret.
    fn symbol_segments(&self, cx: &App) -> Vec<SymbolSegment> {
        let caret = self.editor.read(cx).selection(cx).1;
        symbol_chain(&self.breadcrumb_symbols.symbols, caret)
    }

    /// Move the caret to `offset`.
    pub(crate) fn go_to_symbol(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.set_selection_checked(offset as u64, offset as u64, Reveal::Center, cx);
        });
    }

    /// The strip above the text, or `None` for an editor with no file path or
    /// when the setting hides it.
    pub(super) fn render_breadcrumbs(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !crate::app::settings::boolean(crate::app::settings::BREADCRUMBS_VISIBLE, cx) {
            return None;
        }
        let (path, _) = self.breadcrumb_path(cx)?;
        let files = path.len();
        let mut labels: Vec<(String, IconRef)> = path
            .into_iter()
            .map(|segment| {
                let icon = if segment.file {
                    IconRef::File {
                        file: segment.label.clone(),
                    }
                } else {
                    IconRef::Folder {
                        folder: segment.label.clone(),
                    }
                };
                (segment.label, icon)
            })
            .collect();
        labels.extend(
            self.symbol_segments(cx)
                .into_iter()
                .map(|symbol| (symbol.label, IconRef::Name(symbol.kind.icon()))),
        );
        let icons = crate::app::settings::boolean(crate::app::settings::BREADCRUMBS_ICONS, cx);
        let theme = theme(cx);
        let muted = theme.paint_color(color::BREADCRUMBS_FOREGROUND);
        let active = theme.paint_color(color::BREADCRUMBS_ACTIVE_FOREGROUND);
        let hover = theme.paint_color(color::BREADCRUMBS_HOVER_BACKGROUND);
        let rem = window.rem_size();
        let size = crate::app::zoom::rems(TEXT_SIZE).to_pixels(rem);
        let padding = crate::app::zoom::rems(SEGMENT_PADDING).to_pixels(rem);
        let font = window.text_style().font();
        let measure = |text: &str| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(SharedString::from(text.to_owned()), size, &[run], None)
                .width
        };
        // A strip too narrow for the path drops its leading segments; the
        // file's segment always stays.
        let available = self.bounds.size.width;
        let full = labels.len();
        let mut dropped = 0;
        if available > px(0.) {
            let separator = measure(SEPARATOR);
            let icon = if icons {
                size + crate::app::zoom::rems(ICON_GAP).to_pixels(rem)
            } else {
                px(0.)
            };
            let widths: Vec<Pixels> = labels
                .iter()
                .map(|(label, _)| measure(label) + padding * 2. + separator + icon)
                .collect();
            let mut total: Pixels = widths.iter().copied().sum();
            while dropped + 1 < files && total > available - padding * 2. {
                total -= widths[dropped];
                dropped += 1;
            }
            labels.drain(..dropped);
        }
        let last = labels.len() - 1;
        let bounds = self.breadcrumb_bounds.clone();
        {
            let mut bounds = bounds.borrow_mut();
            bounds.clear();
            bounds.resize(full, Bounds::default());
        }
        let children = labels
            .into_iter()
            .enumerate()
            .flat_map(|(shown, (label, icon))| {
                let index = dropped + shown;
                let selector = format!("breadcrumb-{index}");
                let place = bounds.clone();
                let segment = div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .on_prepaint(move |bounds, _, _| {
                        if let Some(slot) = place.borrow_mut().get_mut(index) {
                            *slot = bounds;
                        }
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let Some(click) = this.breadcrumb_click(Some(index), window, cx) else {
                            return;
                        };
                        cx.emit(click.clone());
                        // Open it once this event has been handled.
                        cx.defer(move |cx| {
                            crate::app::product::open_breadcrumb_dropdown(click, cx)
                        });
                    }))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(crate::app::zoom::rems(ICON_GAP))
                    .px(crate::app::zoom::rems(SEGMENT_PADDING))
                    .rounded(crate::app::zoom::rems(
                        crate::app::design_system::radius::SM,
                    ))
                    .text_color(if shown == last { active } else { muted })
                    .hover(move |style| style.bg(hover))
                    .when(icons, |segment| {
                        segment.child(
                            div()
                                .debug_selector(move || format!("breadcrumb-icon-{index}"))
                                .child(crate::app::icons::AppIcon::new(
                                    crate::app::icons::ref_definition(&icon, false, cx),
                                )),
                        )
                    })
                    .child(label)
                    .into_any_element();
                let separator = (shown != last).then(|| {
                    div()
                        .flex_shrink_0()
                        .text_color(muted)
                        .child(SEPARATOR)
                        .into_any_element()
                });
                [Some(segment), separator].into_iter().flatten()
            });
        Some(
            div()
                .id("breadcrumbs")
                .debug_selector(|| "breadcrumbs".to_owned())
                .flex()
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .overflow_hidden()
                .px(zoom::rems(design_system::space::XS))
                .pt(zoom::rems(design_system::space::XXS))
                .pb(zoom::rems(design_system::chrome::BREADCRUMBS_SPACE_BELOW))
                .text_size(crate::app::zoom::rems(TEXT_SIZE))
                .bg(theme.paint_color(color::BREADCRUMBS_BACKGROUND))
                .children(children)
                .into_any_element(),
        )
    }

    /// The segments of the editor's path and the file's resource, when the
    /// editor shows a file a provider can list.
    fn breadcrumb_path(&self, cx: &App) -> Option<(Vec<Segment>, ResourceUri)> {
        let roots = self.workspace_roots.as_ref()?;
        let uri = self.document_uri(cx)?;
        // Only a resource a provider can list has a path to browse.
        cx.try_global::<crate::app::product::ApplicationFileSystems>()?
            .0
            .provider(&uri)
            .ok()?;
        let path = segments(&uri, roots, home());
        (!path.is_empty()).then_some((path, uri))
    }

    /// A request to open the dropdown of segment `index`, or of the file's
    /// segment, whether or not the strip is shown.
    pub(crate) fn breadcrumb_click(
        &self,
        index: Option<usize>,
        window: &Window,
        cx: &App,
    ) -> Option<BreadcrumbClick> {
        let (path, current) = self.breadcrumb_path(cx)?;
        let symbols = self.symbol_segments(cx);
        let shown = crate::app::settings::boolean(crate::app::settings::BREADCRUMBS_VISIBLE, cx);
        let bounds = self.breadcrumb_bounds.borrow();
        let anchors = (0..path.len() + symbols.len())
            .map(|segment| match bounds.get(segment) {
                Some(bounds) if shown && bounds.size.width > px(0.) => bounds.bottom_left(),
                _ => self.bounds.origin,
            })
            .collect();
        Some(BreadcrumbClick {
            index: index.unwrap_or(path.len() - 1),
            path,
            symbols,
            symbol_tree: Arc::clone(&self.breadcrumb_symbols.symbols),
            current,
            anchors,
            window: window.window_handle(),
            focus: self.focus.downgrade(),
        })
    }

    /// The resource of the document this editor shows, if it has one.
    pub(super) fn document_uri(&self, cx: &App) -> Option<ResourceUri> {
        let identity = self.model.read(cx).document()?;
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .read(cx)
            .document_by_identity(identity)?
            .resource_uri()
            .cloned()
    }
}
