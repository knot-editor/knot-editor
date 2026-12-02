//! The strip of path segments above the text of a file's editor.

use super::*;
use crate::app::convert::ThemePaint as _;
use gpui_component::ElementExt as _;
use knot_model::{
    breadcrumbs::{Segment, segments},
    resource::ResourceUri,
};

/// The home directory as a resource, which paths outside the workspace roots
/// start from when they are under it.
fn home() -> Option<&'static ResourceUri> {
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
    /// The segment whose dropdown opens.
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
            cx.notify();
        }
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
        let (mut path, _) = self.breadcrumb_path(cx)?;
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
        let full = path.len();
        let mut dropped = 0;
        if available > px(0.) {
            let separator = measure(SEPARATOR);
            let widths: Vec<Pixels> = path
                .iter()
                .map(|segment| measure(&segment.label) + padding * 2. + separator)
                .collect();
            let mut total: Pixels = widths.iter().copied().sum();
            while dropped + 1 < path.len() && total > available - padding * 2. {
                total -= widths[dropped];
                dropped += 1;
            }
            path.drain(..dropped);
        }
        let last = path.len() - 1;
        let bounds = self.breadcrumb_bounds.clone();
        {
            let mut bounds = bounds.borrow_mut();
            bounds.clear();
            bounds.resize(full, Bounds::default());
        }
        let children = path.into_iter().enumerate().flat_map(|(shown, segment)| {
            let index = dropped + shown;
            let selector = format!("breadcrumb-{index}");
            let place = bounds.clone();
            let label = div()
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
                    cx.defer(move |cx| crate::app::product::open_breadcrumb_dropdown(click, cx));
                }))
                .flex_shrink_0()
                .px(crate::app::zoom::rems(SEGMENT_PADDING))
                .rounded(crate::app::zoom::rems(crate::app::tokens::radius::SM))
                .text_color(if shown == last { active } else { muted })
                .hover(move |style| style.bg(hover))
                .child(segment.label)
                .into_any_element();
            let separator = (shown != last).then(|| {
                div()
                    .flex_shrink_0()
                    .text_color(muted)
                    .child(SEPARATOR)
                    .into_any_element()
            });
            [Some(label), separator].into_iter().flatten()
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
                .px_1()
                .pt_0p5()
                .pb(crate::app::zoom::rems(3.))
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
        let shown = crate::app::settings::boolean(crate::app::settings::BREADCRUMBS_VISIBLE, cx);
        let bounds = self.breadcrumb_bounds.borrow();
        let anchors = (0..path.len())
            .map(|segment| match bounds.get(segment) {
                Some(bounds) if shown && bounds.size.width > px(0.) => bounds.bottom_left(),
                _ => self.bounds.origin,
            })
            .collect();
        Some(BreadcrumbClick {
            index: index.unwrap_or(path.len() - 1),
            path,
            current,
            anchors,
            window: window.window_handle(),
            focus: self.focus.downgrade(),
        })
    }

    /// The resource of the document this editor shows, if it has one.
    fn document_uri(&self, cx: &App) -> Option<ResourceUri> {
        let identity = self.model.read(cx).document()?;
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .read(cx)
            .document_by_identity(identity)?
            .resource_uri()
            .cloned()
    }
}
