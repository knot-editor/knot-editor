//! A web view a package creates and places in a layout.
//!
//! The view knows nothing of its content: it holds the HTML its package set,
//! the messages waiting for the page, and the channel that carries the page's
//! events back to the package. A layout shows it in at most one place at a
//! time; the layout that shows it holds its placement.
//!
//! The first time it is painted in a window with a native window, it creates
//! its native page there, a child view placed over the gpui content in each
//! frame. The window root paints [`frame_end`] last, which hides every page
//! of the window that was not painted that frame, so pages follow tab
//! switches, hidden tool windows, and layout changes. Each card paints
//! [`card_inside`] first, so a page rounds the corners it shares with its card.
//! Without a native page (tests, unsupported platforms) the view paints a
//! placeholder.
//!
//! A native page covers whatever gpui paints over it, so each element drawn
//! over the workbench (menus, pickers, notices, tooltips, drags) reports its
//! bounds to [`overlay`] as it prepaints. Pages are shown as they paint,
//! after every element has prepainted: a page an overlay covers takes a
//! snapshot, hides once it arrives, and paints the snapshot in its place
//! until the overlay leaves.

use std::rc::{Rc, Weak};
use std::sync::Arc;

use futures::channel::mpsc::UnboundedSender;
use gpui::{prelude::*, *};
use knot_model::extensions::package::PackageAssets;
use knot_model::resource::ResourceUri;
use knot_model::web;
use knot_protocol::{Command, CommandOutcome};
use knot_webview::{Assets, Cover, Edit, Frame, Key, Origin, Page, PageEvent, Paint};

use super::commands::declarations::{CommandContext, command};
use super::commands::dispatch::ProductCommandTarget;
use super::convert::ThemePaint as _;
use super::product::{ApplicationFileSystems, KnotWindow};
use super::theme::{self, chrome, color};
use super::workbench::CommandView;
use super::zoom;
use crate::app::design_system;
use knot_model::editor::commands::{
    COPY_COMMAND, CUT_COMMAND, PASTE_COMMAND, REDO_COMMAND, SELECT_ALL_COMMAND, UNDO_COMMAND,
};

/// How pages are served: over the `knot` scheme, under the model's policy.
const fn origin(remote: bool) -> Origin {
    Origin {
        scheme: web::SCHEME,
        url: web::page_url(),
        content_security_policy: web::content_security_policy(remote),
        is_page: |url| web::navigation(url) == web::Navigation::Page,
    }
}

/// What the page sends its package.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WebEvent {
    /// A message the page posted, as JSON text.
    Message(String),
    /// A link the user followed in the page.
    Link(String),
}

pub(crate) struct WebView {
    html: String,
    /// The files of the creating package that the page can load.
    assets: PackageAssets,
    roots: Vec<ResourceUri>,
    /// Whether the page may load `https:` resources.
    remote: bool,
    /// Messages for the page, as JSON text, in order, waiting until its
    /// bridge is ready.
    posted: Vec<String>,
    /// Where the page's events go; none once the package ended the view.
    events: Option<UnboundedSender<WebEvent>>,
    /// The layout that shows the view, while one does.
    placement: Weak<()>,
    focus: FocusHandle,
    /// The script that gives the page the application theme.
    theme: String,
    _theme_subscription: Subscription,
    native: Option<Native>,
    /// Why the platform gave no native page; the view paints it instead of
    /// the page.
    unavailable: Option<String>,
}

/// A native page in one window.
struct Native {
    /// Shared so a capture can start outside the frame.
    page: Rc<Page>,
    window: AnyWindowHandle,
    /// Whether the current document's bridge is ready for messages.
    ready: bool,
    /// Whether the page was painted in the current frame.
    painted: bool,
    /// Where the page shows this frame, if anywhere.
    frame: Option<Frame>,
    cover: Cover<Arc<RenderImage>>,
    /// Whether the page was hidden under an overlay last frame.
    covered: bool,
    zoom: f32,
    /// Whether the page holds the keyboard.
    focused: bool,
    _subscriptions: [Subscription; 2],
}

/// The web views with a native page, which the frame end visits.
#[derive(Default)]
struct NativeWebViews(Vec<WeakEntity<WebView>>);

impl Global for NativeWebViews {}

/// The bounds of the elements drawn over web pages in the window being
/// drawn.
#[derive(Default)]
struct Overlays {
    window: Option<AnyWindowHandle>,
    bounds: Vec<Bounds<Pixels>>,
}

impl Global for Overlays {}

/// The inside of the card painted most recently, and the radius of its
/// corners there.
struct CardInside {
    bounds: Bounds<Pixels>,
    radius: Pixels,
}

impl Global for CardInside {}

impl WebView {
    pub(crate) fn new(
        html: String,
        assets: PackageAssets,
        roots: Vec<ResourceUri>,
        remote: bool,
        events: UnboundedSender<WebEvent>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            html,
            assets,
            roots,
            remote,
            posted: Vec::new(),
            events: Some(events),
            placement: Weak::new(),
            focus: cx.focus_handle(),
            theme: theme::web_script(cx),
            _theme_subscription: cx.observe_global::<theme::ApplicationTheme>(|view, cx| {
                view.theme = theme::web_script(cx);
                if let Some(native) = &view.native {
                    native.page.evaluate(&view.theme);
                }
            }),
            native: None,
            unavailable: None,
        }
    }

    pub(crate) fn set_html(&mut self, html: String, cx: &mut Context<Self>) {
        self.html = html;
        if let Some(native) = &mut self.native {
            native.ready = false;
            native.page.load_html(&self.html);
        }
        cx.notify();
    }

    /// Send a message to the page, as JSON text.
    pub(crate) fn post(&mut self, message: String) {
        self.posted.push(message);
        self.flush();
    }

    /// End the view: its page goes away and sends nothing more, and it shows
    /// that it is closed wherever a layout still holds it.
    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.events = None;
        self.posted.clear();
        self.native = None;
        cx.notify();
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.events.is_none()
    }

    /// The layout token of the layout that shows the view, if one does.
    pub(crate) fn placement(&self) -> Option<Rc<()>> {
        self.placement.upgrade()
    }

    /// Record that the layout holding `token` shows the view.
    pub(crate) fn place(&mut self, token: &Rc<()>) {
        self.placement = Rc::downgrade(token);
    }

    /// Record that the layout holding `token` no longer shows the view.
    pub(crate) fn unplace(&mut self, token: &Rc<()>) {
        if self
            .placement
            .upgrade()
            .is_some_and(|placed| Rc::ptr_eq(&placed, token))
        {
            self.placement = Weak::new();
        }
    }

    /// Hand the waiting messages to the page once its bridge is ready.
    fn flush(&mut self) {
        let Some(native) = self.native.as_ref().filter(|native| native.ready) else {
            return;
        };
        for message in self.posted.drain(..) {
            if let Some(script) = knot_webview::deliver_script(&message) {
                native.page.evaluate(&script);
            }
        }
    }

    /// What the page's bridge reported.
    fn page_event(&mut self, event: PageEvent, cx: &mut Context<Self>) {
        match event {
            PageEvent::Ready => {
                if let Some(native) = &mut self.native {
                    native.ready = true;
                }
                self.flush();
            }
            PageEvent::Message(message) => {
                if let Some(events) = &self.events {
                    let _ = events.unbounded_send(WebEvent::Message(message));
                }
            }
            PageEvent::Link(url) => {
                if let Some(events) = &self.events {
                    let _ = events.unbounded_send(WebEvent::Link(url));
                }
            }
            // The page already holds the keyboard; the leaf follows.
            PageEvent::Clicked => {
                let Some(native) = &mut self.native else {
                    return;
                };
                native.focused = true;
                let (window, focus) = (native.window, self.focus.clone());
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| window.focus(&focus, cx));
                });
            }
        }
    }

    /// Carry out an editing command on the page.
    pub(crate) fn edit(&self, edit: Edit) -> bool {
        self.native
            .as_ref()
            .map(|native| native.page.edit(edit))
            .is_some()
    }

    /// Hand a key the keymap claimed, or a sequence gave up on, to the page.
    pub(crate) fn replay(&self, key: &Key) {
        if let Some(native) = &self.native {
            native.page.replay(key);
        }
    }

    /// Create the native page in `window`, replacing one in another window.
    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        if self.unavailable.is_some()
            || self.is_closed()
            || self.native.as_ref().is_some_and(|n| n.window == handle)
        {
            return;
        }
        let this = cx.weak_entity();
        let app = cx.to_async();
        // The engine reports from inside its own callback, where the app may
        // be in use; the report reaches the view on a later foreground turn.
        let on_event = move |event| {
            let this = this.clone();
            app.spawn(async move |cx| this.update(cx, |view, cx| view.page_event(event, cx)))
                .detach();
        };
        // The key arrives synchronously from the platform, and the window's
        // key routing decides it. When the app is in use, as in a nested run
        // loop, the page takes the key.
        let key_app = cx.to_async();
        let on_key = move |key: &Key| {
            key_app
                .clone()
                .update_window(handle, |_, window, cx| {
                    let Some(Some(root)) = window.root::<KnotWindow>() else {
                        return false;
                    };
                    root.update(cx, |root, cx| root.web_key_down(key, window, cx))
                })
                .unwrap_or(false)
        };
        let files = self.assets.clone();
        let roots = self.roots.clone();
        let providers = cx
            .try_global::<ApplicationFileSystems>()
            .map(|filesystems| filesystems.0.clone());
        let background = cx.background_executor().clone();
        let assets: Assets = Arc::new(move |path, reply| {
            if path.starts_with(web::RESOURCE_PREFIX) {
                let (Some(providers), path) = (providers.clone(), path.to_owned()) else {
                    return reply(None);
                };
                let roots = roots.clone();
                background
                    .spawn(
                        async move { reply(web::read_resource(&providers, &roots, &path).await) },
                    )
                    .detach();
            } else {
                reply(files.serve(path));
            }
        });
        match Page::new(
            &*window,
            origin(self.remote),
            &self.theme,
            &self.html,
            assets,
            on_event,
            on_key,
        ) {
            Ok(page) => {
                let (focus_in_view, focus_out_view) = (cx.weak_entity(), cx.weak_entity());
                let focus_in = window.on_focus_in(&self.focus, cx, move |_, cx| {
                    focus_in_view
                        .update(cx, |view, _| view.set_keyboard(true))
                        .ok();
                });
                let focus_out = window.on_focus_out(&self.focus, cx, move |_, _, cx| {
                    focus_out_view
                        .update(cx, |view, _| view.set_keyboard(false))
                        .ok();
                });
                self.native = Some(Native {
                    page: Rc::new(page),
                    window: handle,
                    ready: false,
                    painted: false,
                    frame: None,
                    cover: Cover::default(),
                    covered: false,
                    zoom: 1.,
                    focused: false,
                    _subscriptions: [focus_in, focus_out],
                });
                let this = cx.weak_entity();
                cx.default_global::<NativeWebViews>().0.push(this);
                start_pump(cx);
                cx.notify();
            }
            Err(error) => {
                if matches!(error, knot_webview::Error::NoWindow) {
                    self.unavailable = Some(String::new());
                } else {
                    tracing::warn!(%error, "web view has no native page");
                    self.unavailable = Some(error.to_string());
                }
                self.native = None;
                cx.notify();
            }
        }
    }

    /// Move the keyboard to the page, or back to the window.
    fn set_keyboard(&mut self, page: bool) {
        if let Some(native) = &mut self.native
            && std::mem::replace(&mut native.focused, page) != page
        {
            if page {
                native.page.focus();
            } else {
                native.page.blur();
            }
        }
    }

    /// Lay the native page out at `bounds` for this frame.
    fn prepaint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.attach(window, cx);
        let Some(native) = &mut self.native else {
            return;
        };
        let card = cx.try_global::<CardInside>();
        native.frame = knot_webview::frame(
            rect(bounds),
            rect(window.content_mask().bounds),
            card.map(|card| rect(card.bounds)),
            card.map_or(0., |card| f64::from(card.radius)),
        );
        let zoom = zoom::factor(cx);
        if native.zoom != zoom {
            native.zoom = zoom;
            native.page.set_zoom(f64::from(zoom));
        }
        native.painted = native.frame.is_some();
    }

    /// Show the live page in its frame, or its snapshot while an overlay
    /// covers it.
    fn paint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(native) = &mut self.native else {
            return;
        };
        let frame = native.frame;
        let covered = frame.is_some_and(|frame| {
            knot_webview::covered(frame.rect, overlays(window.window_handle(), cx).map(rect))
        });
        let scale = f64::from(window.scale_factor());
        match native.cover.paint(covered) {
            Paint::Live => native.page.show(frame, scale),
            Paint::Snapshot => {
                native.page.show(frame, scale);
                // Windows delivers window messages, gpui's included, while a
                // capture starts; started after the frame, they find the app
                // free.
                let page = native.page.clone();
                cx.spawn(async move |this, cx| {
                    let app = cx.clone();
                    page.snapshot(move |snapshot| {
                        app.spawn(async move |cx| {
                            this.update(cx, |view, cx| view.snapshot_arrived(snapshot, cx))
                        })
                        .detach();
                    });
                })
                .detach();
            }
            Paint::Covered(image) => {
                native.page.show(None, scale);
                native.covered = true;
                if let (Some(image), Some(frame)) = (image, frame) {
                    let bounds = bounds(frame.rect);
                    let radius = px(frame.radius as f32);
                    let corner = |rounded: bool| if rounded { radius } else { px(0.) };
                    let corners = Corners {
                        top_left: corner(frame.corners.top_left),
                        top_right: corner(frame.corners.top_right),
                        bottom_right: corner(frame.corners.bottom_right),
                        bottom_left: corner(frame.corners.bottom_left),
                    };
                    let _ = window.paint_image(bounds, bounds, corners, image, 0, false);
                }
                return;
            }
        }
        // A focused leaf gives its page the keyboard once the page shows,
        // including again after an overlay hid it.
        let uncovered = std::mem::take(&mut native.covered);
        if native.painted && (!native.focused || uncovered) && self.focus.is_focused(window) {
            native.focused = true;
            native.page.focus();
        }
    }

    fn snapshot_arrived(
        &mut self,
        snapshot: Option<knot_webview::Snapshot>,
        cx: &mut Context<Self>,
    ) {
        let image = snapshot.and_then(|snapshot| {
            let format = match snapshot.format {
                knot_webview::SnapshotFormat::Tiff => ImageFormat::Tiff,
                knot_webview::SnapshotFormat::Png => ImageFormat::Png,
            };
            Image::from_bytes(format, snapshot.bytes)
                .to_image_data(cx.svg_renderer())
                .ok()
        });
        if let Some(native) = &mut self.native
            && native.cover.arrived(image)
        {
            cx.notify();
        }
    }

    /// Hide the pages of `window` that were not painted this frame.
    fn end_frame(window: AnyWindowHandle, cx: &mut App) {
        let Some(views) = cx.try_global::<NativeWebViews>() else {
            return;
        };
        let views = views.0.clone();
        for view in views.iter().filter_map(WeakEntity::upgrade) {
            view.update(cx, |view, _| {
                if let Some(native) = view.native.as_mut().filter(|n| n.window == window)
                    && !std::mem::take(&mut native.painted)
                {
                    native.page.show(None, 1.);
                }
            });
        }
        let live = views
            .into_iter()
            .filter(|view| {
                view.upgrade()
                    .is_some_and(|view| view.read(cx).native.is_some())
            })
            .collect();
        cx.global_mut::<NativeWebViews>().0 = live;
    }

    #[cfg(test)]
    pub(crate) fn theme_script(&self) -> &str {
        &self.theme
    }

    #[cfg(test)]
    pub(crate) fn html(&self) -> &str {
        &self.html
    }

    #[cfg(test)]
    pub(crate) fn posted(&self) -> &[String] {
        &self.posted
    }

    /// Deliver an event as the page would.
    #[cfg(test)]
    pub(crate) fn deliver(&self, event: WebEvent) {
        if let Some(events) = &self.events {
            let _ = events.unbounded_send(event);
        }
    }

    /// Report from the page's bridge as the native page would.
    #[cfg(test)]
    pub(crate) fn report(&mut self, event: PageEvent, cx: &mut Context<Self>) {
        self.page_event(event, cx);
    }
}

/// Drive the engine's event loop beside gpui's, once per application.
fn start_pump(cx: &mut App) {
    struct Pumping;
    impl Global for Pumping {}
    if cx.has_global::<Pumping>() {
        return;
    }
    cx.set_global(Pumping);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(8))
                .await;
            knot_webview::pump();
        }
    })
    .detach();
}

fn bounds(rect: knot_webview::Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(rect.x as f32), px(rect.y as f32)),
        size(px(rect.width as f32), px(rect.height as f32)),
    )
}

fn rect(bounds: Bounds<Pixels>) -> knot_webview::Rect {
    knot_webview::Rect {
        x: f64::from(bounds.origin.x),
        y: f64::from(bounds.origin.y),
        width: f64::from(bounds.size.width),
        height: f64::from(bounds.size.height),
    }
}

impl Focusable for WebView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WebView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::theme(cx);
        let root = div()
            .id("web-view")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
            );
        // The native page covers the view; nothing paints behind it, so its
        // rounded corners show the card.
        let placeholder = self.native.is_none().then(|| {
            let label = match &self.unavailable {
                _ if self.is_closed() => "Web view closed".to_owned(),
                Some(error) if !error.is_empty() => error.clone(),
                _ => "Web view".to_owned(),
            };
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.paint_color(color::EDITOR_BACKGROUND))
                .text_size(zoom::rems(design_system::text::UI))
                .text_color(theme.paint_color(color::TEXT_MUTED))
                .child(label)
        });
        let page = (self.unavailable.is_none() && !self.is_closed())
            .then(|| PageElement { view: cx.entity() });
        root.children(placeholder).children(page)
    }
}

/// Where the native page goes: it fills its parent and places the page over
/// itself in prepaint.
struct PageElement {
    view: Entity<WebView>,
}

impl Element for PageElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(px(0.).into()),
            size: Size::full(),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view
            .update(cx, |view, cx| view.prepaint(bounds, window, cx));
        window.insert_hitbox(bounds, HitboxBehavior::Normal);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| view.paint(window, cx));
    }
}

/// An element a card paints first, filling its inside, so the web pages in
/// the card know its corners.
pub(crate) fn card_inside() -> impl IntoElement {
    canvas(
        |bounds, window, cx| {
            let chrome = chrome(cx);
            let radius = zoom::rems(chrome.card_radius).to_pixels(window.rem_size())
                - zoom::rems(chrome.card_border).to_pixels(window.rem_size());
            cx.set_global(CardInside {
                bounds,
                radius: radius.max(px(0.)),
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Start a frame of `window`, before any overlay reports itself.
pub(crate) fn begin_frame(window: &Window, cx: &mut App) {
    cx.set_global(Overlays {
        window: Some(window.window_handle()),
        bounds: Vec::new(),
    });
}

/// Record `bounds` as drawn over the web pages of `window` this frame. An
/// element drawn over the workbench calls it as it prepaints.
pub(crate) fn overlay(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let overlays = cx.default_global::<Overlays>();
    if overlays.window == Some(window.window_handle()) {
        overlays.bounds.push(bounds);
    }
}

/// The bounds of the overlays drawn over `window` in its last frame.
pub(crate) fn overlays(
    window: AnyWindowHandle,
    cx: &App,
) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
    cx.try_global::<Overlays>()
        .filter(|overlays| overlays.window == Some(window))
        .into_iter()
        .flat_map(|overlays| overlays.bounds.iter().copied())
}

/// Assert that an overlay was reported over the element `selector` names in
/// `window`'s last frame.
#[cfg(test)]
pub(crate) fn assert_overlay(
    window: AnyWindowHandle,
    selector: &'static str,
    cx: &mut gpui::TestAppContext,
) {
    let bounds = gpui::VisualTestContext::from_window(window, cx)
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not painted"));
    assert_overlay_over(window, bounds, cx);
}

/// Assert that an overlay was reported over all of `bounds` in `window`'s
/// last frame.
#[cfg(test)]
pub(crate) fn assert_overlay_over(
    window: AnyWindowHandle,
    bounds: Bounds<Pixels>,
    cx: &gpui::TestAppContext,
) {
    let reported =
        cx.read(|cx| overlays(window, cx).any(|overlay| overlay.intersect(&bounds) == bounds));
    assert!(reported, "no overlay was reported over {bounds:?}");
}

/// An element the window root paints last, which hides the pages of the
/// window that were not painted this frame.
pub(crate) fn frame_end() -> impl IntoElement {
    canvas(
        |_, window, cx| WebView::end_frame(window.window_handle(), cx),
        |_, _, _, _| {},
    )
    .absolute()
}

fn claim_web(_: &Command, target: &ProductCommandTarget, cx: &App) -> bool {
    matches!(target.command_view(cx), Some(CommandView::Web(_)))
}

/// The clipboard, select-all, and undo commands act on the page's own
/// content.
#[command(knot_model::editor::commands::SELECT_ALL_COMMAND, title = "Select All", description = "Select the whole document.", participant = Web, claim = claim_web)]
#[command(knot_model::editor::commands::UNDO_COMMAND, title = "Undo", keywords = ["revert"], description = "Undo the last edit.", participant = Web, claim = claim_web)]
#[command(knot_model::editor::commands::REDO_COMMAND, title = "Redo", description = "Redo the last undone edit.", participant = Web, claim = claim_web)]
#[command(knot_model::editor::commands::CUT_COMMAND, title = "Cut", icon = "edit.cut", description = "Cut the selection to the clipboard.", participant = Web, claim = claim_web)]
#[command(knot_model::editor::commands::COPY_COMMAND, title = "Copy", icon = "edit.copy", description = "Copy the selection to the clipboard.", participant = Web, claim = claim_web)]
#[command(knot_model::editor::commands::PASTE_COMMAND, title = "Paste", icon = "edit.paste", description = "Paste from the clipboard.", participant = Web, claim = claim_web)]
async fn web_edit(context: CommandContext, (): ()) -> Result<(), CommandOutcome> {
    let edit = match context.name {
        COPY_COMMAND => Edit::Copy,
        CUT_COMMAND => Edit::Cut,
        PASTE_COMMAND => Edit::Paste,
        SELECT_ALL_COMMAND => Edit::SelectAll,
        UNDO_COMMAND => Edit::Undo,
        REDO_COMMAND => Edit::Redo,
        _ => return Err(CommandOutcome::Unavailable),
    };
    context
        .foreground(move |target, cx| {
            let Some(CommandView::Web(view)) = target.command_view(cx) else {
                return Err(CommandOutcome::InvalidTarget);
            };
            if view.read(cx).edit(edit) {
                Ok(())
            } else {
                Err(CommandOutcome::Unavailable)
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, TestAppContext};
    use knot_webview::PageEvent;

    use knot_model::extensions::package::PackageAssets;

    use super::{WebEvent, WebView};

    #[gpui::test]
    fn a_theme_change_reaches_the_view(cx: &mut TestAppContext) {
        let (sender, _receiver) = futures::channel::mpsc::unbounded();
        let view = cx.new(|cx| {
            WebView::new(
                "<p>".into(),
                PackageAssets::None,
                Vec::new(),
                false,
                sender,
                cx,
            )
        });
        let dark = view.read_with(cx, |view, _| view.theme_script().to_owned());
        assert!(dark.contains("colorScheme = \"dark\""));
        cx.update(|cx| {
            crate::app::theme::set_theme(
                crate::app::theme::Theme::defaults(
                    crate::app::theme::Appearance::Light,
                    &crate::app::theme::native_color_definitions(),
                ),
                cx,
            );
        });
        let light = view.read_with(cx, |view, _| view.theme_script().to_owned());
        assert!(light.contains("colorScheme = \"light\""));
    }

    #[gpui::test]
    fn page_messages_reach_the_package_until_the_view_ends(cx: &mut TestAppContext) {
        let (sender, mut receiver) = futures::channel::mpsc::unbounded();
        let view = cx.new(|cx| {
            WebView::new(
                "<p>".into(),
                PackageAssets::None,
                Vec::new(),
                false,
                sender,
                cx,
            )
        });
        view.update(cx, |view, cx| {
            view.report(PageEvent::Message("{\"a\":1}".into()), cx);
        });
        assert_eq!(
            receiver.try_recv().ok(),
            Some(WebEvent::Message("{\"a\":1}".into()))
        );
        view.update(cx, |view, cx| {
            view.close(cx);
            view.report(PageEvent::Message("2".into()), cx);
        });
        assert_eq!(receiver.try_recv().ok(), None);
    }

    #[gpui::test]
    fn page_links_reach_the_package(cx: &mut TestAppContext) {
        let (sender, mut receiver) = futures::channel::mpsc::unbounded();
        let view = cx.new(|cx| {
            WebView::new(
                "<p>".into(),
                PackageAssets::None,
                Vec::new(),
                false,
                sender,
                cx,
            )
        });
        view.update(cx, |view, cx| {
            view.report(PageEvent::Link("https://example.com/".into()), cx);
        });
        assert_eq!(
            receiver.try_recv().ok(),
            Some(WebEvent::Link("https://example.com/".into()))
        );
    }

    #[gpui::test]
    fn messages_wait_for_a_native_page(cx: &mut TestAppContext) {
        let (sender, _receiver) = futures::channel::mpsc::unbounded();
        let view = cx.new(|cx| {
            WebView::new(
                "<p>".into(),
                PackageAssets::None,
                Vec::new(),
                false,
                sender,
                cx,
            )
        });
        view.update(cx, |view, cx| {
            view.post("1".into());
            // A bridge without a page to hand them to keeps them waiting.
            view.report(PageEvent::Ready, cx);
            view.post("2".into());
            assert_eq!(view.posted(), ["1", "2"]);
        });
    }
}
