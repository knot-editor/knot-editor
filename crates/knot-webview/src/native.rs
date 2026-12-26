//! Pages as wry child views of the window: WKWebView on macOS, WebView2 on
//! Windows, WebKitGTK on X11.

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_quartz_core::CACornerMask;
use raw_window_handle::HasWindowHandle;
#[cfg(target_os = "macos")]
use wry::WebViewExtMacOS as _;
use wry::dpi::{LogicalPosition, LogicalSize};

#[cfg(not(target_os = "linux"))]
use crate::SnapshotFormat;
use crate::{Assets, BRIDGE, Edit, Error, Frame, Key, Origin, PageEvent, Snapshot, page_event};

#[cfg(target_os = "linux")]
pub(crate) use linux::pump;

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::c_ulong;
    use std::num::NonZeroU64;

    use raw_window_handle::{
        HandleError, HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle,
    };

    use crate::Error;

    /// An X11 window as the Xlib handle wry asks for; gpui hands out the same
    /// window as an XCB handle.
    pub(super) struct Xlib(NonZeroU64);

    impl HasWindowHandle for Xlib {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let handle = XlibWindowHandle::new(self.0.get() as c_ulong);
            // SAFETY: the X11 window ID comes from a live parent window.
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Xlib(handle)) })
        }
    }

    /// The X11 window behind `raw`; Wayland and other windows are refused.
    pub(super) fn x11_window(raw: RawWindowHandle) -> Result<Xlib, Error> {
        match raw {
            RawWindowHandle::Xcb(handle) => Ok(Xlib(NonZeroU64::from(handle.window))),
            RawWindowHandle::Xlib(handle) => NonZeroU64::new(handle.window)
                .map(Xlib)
                .ok_or(Error::NoWindow),
            RawWindowHandle::Wayland(_) => Err(Error::Wayland),
            _ => Err(Error::Unsupported),
        }
    }

    /// Initialize GTK on X11 for the foreground thread, and take the X11
    /// parent of the window.
    pub(super) fn parent(parent: &impl HasWindowHandle) -> Result<Xlib, Error> {
        let window = x11_window(
            parent
                .window_handle()
                .map_err(|_| Error::NoWindow)?
                .as_raw(),
        )?;
        if !gtk::is_initialized() {
            // gpui may run on XWayland, where GTK would pick Wayland.
            gdk::set_allowed_backends("x11");
            // The application binary sets WEBKIT_DISABLE_DMABUF_RENDERER at
            // process start before threads exist.
            gtk::init().map_err(|error| Error::Engine(error.to_string()))?;
        }
        Ok(window)
    }

    /// GTK multiplies the bounds it is given by its own scale (`GDK_SCALE`).
    pub(crate) fn gtk_scale() -> f64 {
        use gdk::prelude::MonitorExt;
        gdk::Display::default()
            .and_then(|display| display.primary_monitor())
            .map_or(1.0, |monitor| f64::from(monitor.scale_factor()))
    }

    /// Run the pending GTK events.
    pub(crate) fn pump() {
        if gtk::is_initialized() {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::num::{NonZeroU32, NonZeroU64};

        use raw_window_handle::{RawWindowHandle, WaylandWindowHandle, XcbWindowHandle};

        use super::*;

        #[test]
        fn x11_windows_are_taken_and_wayland_is_refused() {
            let xcb = RawWindowHandle::Xcb(XcbWindowHandle::new(NonZeroU32::new(7).unwrap()));
            assert_eq!(x11_window(xcb).unwrap().0, NonZeroU64::new(7).unwrap());
            let wayland =
                RawWindowHandle::Wayland(WaylandWindowHandle::new(std::ptr::NonNull::dangling()));
            assert!(matches!(x11_window(wayland), Err(Error::Wayland)));
        }
    }
}

/// Key-down and click monitors for one page, active while it lives.
#[cfg(target_os = "macos")]
mod monitor {
    use std::cell::RefCell;
    use std::ptr::NonNull;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2::Message as _;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSResponder, NSView,
    };

    use crate::{Key, Modifiers, PageEvent};

    /// The last key handed to a page, which the page may send back unused.
    pub(super) type Delivered = Rc<RefCell<Option<Retained<NSEvent>>>>;

    /// Hand `event` to `responder`, the page's view with the keyboard.
    pub(super) fn deliver(delivered: &Delivered, responder: &NSResponder, event: &NSEvent) {
        delivered.replace(Some(event.retain()));
        responder.keyDown(event);
    }

    /// Removes the monitor when dropped.
    pub(super) struct Monitor(Retained<AnyObject>);

    impl Drop for Monitor {
        fn drop(&mut self) {
            // SAFETY: `self.0` is the monitor token returned by `addLocalMonitor...`.
            unsafe { NSEvent::removeMonitor(&self.0) };
        }
    }

    /// Watch the events of `page`'s window: a key-down while the page holds
    /// the keyboard goes to `on_key`, which claims it or leaves it for the
    /// page, and a click inside the page is reported.
    ///
    /// A key left for the page is handed to it directly. Passed on through
    /// the window, the window's own view would take a key without `⌘` as
    /// text input first and type its legacy character code into the page. A
    /// `⌘` key still passes through the window, so the menu can take it. A
    /// key the page sends back unused is dropped: the keymap already left it.
    pub(super) fn install(
        page: Retained<NSView>,
        on_event: Rc<dyn Fn(PageEvent)>,
        on_key: impl Fn(&Key) -> bool + 'static,
        delivered: Delivered,
    ) -> Option<Monitor> {
        let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid `NSEvent` pointer for the duration of the handler.
            let ns_event = unsafe { event.as_ref() };
            if !in_window_of(ns_event, &page) {
                return event.as_ptr();
            }
            match ns_event.r#type() {
                NSEventType::KeyDown if page_has_keyboard(&page) => {
                    if delivered
                        .borrow()
                        .as_ref()
                        .is_some_and(|sent| std::ptr::eq(&**sent, ns_event))
                    {
                        return std::ptr::null_mut();
                    }
                    if key_of(ns_event).is_some_and(|key| on_key(&key)) {
                        return std::ptr::null_mut();
                    }
                    if !ns_event
                        .modifierFlags()
                        .contains(NSEventModifierFlags::Command)
                        && let Some(responder) =
                            page.window().and_then(|window| window.firstResponder())
                    {
                        deliver(&delivered, &responder, ns_event);
                        return std::ptr::null_mut();
                    }
                }
                NSEventType::LeftMouseDown if click_inside(ns_event, &page) => {
                    on_event(PageEvent::Clicked);
                }
                _ => {}
            }
            event.as_ptr()
        });
        let mask = NSEventMask::KeyDown | NSEventMask::LeftMouseDown;
        // SAFETY: `block` has the signature AppKit expects for a local event monitor.
        let monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) }?;
        Some(Monitor(monitor))
    }

    fn in_window_of(event: &NSEvent, page: &NSView) -> bool {
        // Monitors run on the main thread.
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return false;
        };
        match (event.window(mtm), page.window()) {
            (Some(of_event), Some(of_page)) => std::ptr::eq(&*of_event, &*of_page),
            _ => false,
        }
    }

    fn page_has_keyboard(page: &NSView) -> bool {
        page.window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| {
                responder
                    .downcast_ref::<NSView>()
                    .is_some_and(|view| view.isDescendantOf(page))
            })
    }

    fn click_inside(event: &NSEvent, page: &NSView) -> bool {
        if page.isHidden() {
            return false;
        }
        let point = page.convertPoint_fromView(event.locationInWindow(), None);
        let bounds = page.bounds();
        point.x >= bounds.origin.x
            && point.y >= bounds.origin.y
            && point.x < bounds.origin.x + bounds.size.width
            && point.y < bounds.origin.y + bounds.size.height
    }

    /// The key a key-down event types.
    fn key_of(event: &NSEvent) -> Option<Key> {
        let flags = event.modifierFlags();
        let modifiers = Modifiers {
            control: flags.contains(NSEventModifierFlags::Control),
            alt: flags.contains(NSEventModifierFlags::Option),
            shift: flags.contains(NSEventModifierFlags::Shift),
            platform: flags.contains(NSEventModifierFlags::Command),
        };
        let key = match event.keyCode() {
            0x24 | 0x4C => "enter".to_owned(),
            0x30 => "tab".to_owned(),
            0x31 => "space".to_owned(),
            0x33 => "backspace".to_owned(),
            0x35 => "escape".to_owned(),
            0x75 => "delete".to_owned(),
            0x7B => "left".to_owned(),
            0x7C => "right".to_owned(),
            0x7D => "down".to_owned(),
            0x7E => "up".to_owned(),
            0x73 => "home".to_owned(),
            0x77 => "end".to_owned(),
            0x74 => "pageup".to_owned(),
            0x79 => "pagedown".to_owned(),
            0x7A => "f1".to_owned(),
            0x78 => "f2".to_owned(),
            0x63 => "f3".to_owned(),
            0x76 => "f4".to_owned(),
            0x60 => "f5".to_owned(),
            0x61 => "f6".to_owned(),
            0x62 => "f7".to_owned(),
            0x64 => "f8".to_owned(),
            0x65 => "f9".to_owned(),
            0x6D => "f10".to_owned(),
            0x67 => "f11".to_owned(),
            0x6F => "f12".to_owned(),
            _ => event
                .charactersIgnoringModifiers()?
                .to_string()
                .to_lowercase(),
        };
        if key.is_empty() {
            return None;
        }
        // Named keys report private-use characters, which type nothing.
        let key_char = (!modifiers.platform && !modifiers.control)
            .then(|| event.characters().map(|text| text.to_string()))
            .flatten()
            .filter(|text| {
                !text.is_empty()
                    && !text
                        .chars()
                        .any(|c| c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c))
            });
        Some(Key {
            key,
            key_char,
            modifiers,
            event: Some(event.retain()),
        })
    }
}

/// The whole content of `stream`, read from its start.
#[cfg(target_os = "windows")]
fn read_stream(stream: &windows::Win32::System::Com::IStream) -> Option<Vec<u8>> {
    use windows::Win32::System::Com::STREAM_SEEK_SET;

    // SAFETY: the stream is a live COM object and the buffer outlives each read.
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let mut read = 0;
            stream
                .Read(
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    Some(&mut read),
                )
                .ok()
                .ok()?;
            if read == 0 {
                return Some(bytes);
            }
            bytes.extend_from_slice(&chunk[..read as usize]);
        }
    }
}

type Response = wry::http::Response<Cow<'static, [u8]>>;

/// Answer a request over the page's scheme: the document with its policy, or
/// a file the application finds, which may answer later.
fn respond(
    origin: Origin,
    html: &Mutex<String>,
    assets: &Assets,
    path: &str,
    reply: impl FnOnce(Response) + Send + 'static,
) {
    let builder = wry::http::Response::builder();
    if path == "/" || path.is_empty() {
        let html = html.lock().unwrap_or_else(|e| e.into_inner()).clone();
        reply(
            builder
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Content-Security-Policy", origin.content_security_policy)
                .body(Cow::Owned(html.into_bytes()))
                .unwrap_or_default(),
        );
    } else {
        assets(
            path,
            Box::new(move |found| {
                reply(
                    match found {
                        Some((bytes, content_type)) => builder
                            .header("Content-Type", content_type)
                            .body(Cow::Owned(bytes)),
                        None => builder.status(404).body(Cow::Borrowed(&b""[..])),
                    }
                    .unwrap_or_default(),
                )
            }),
        );
    }
}

pub(crate) struct Page {
    view: wry::WebView,
    #[cfg(target_os = "macos")]
    _monitor: Option<monitor::Monitor>,
    #[cfg(target_os = "macos")]
    delivered: monitor::Delivered,
    origin: Origin,
    /// The document the scheme serves.
    html: Arc<Mutex<String>>,
    /// The frame the page shows in, or none while hidden.
    shown: Cell<Option<Frame>>,
}

impl Page {
    pub(crate) fn new(
        parent: &impl HasWindowHandle,
        origin: Origin,
        script: &str,
        html: &str,
        assets: Assets,
        on_event: impl Fn(PageEvent) + 'static,
        on_key: impl Fn(&Key) -> bool + 'static,
    ) -> Result<Self, Error> {
        #[cfg(target_os = "linux")]
        let parent = linux::parent(parent)?;
        // Key routing exists on macOS only so far.
        #[cfg(not(target_os = "macos"))]
        let _ = on_key;
        let on_event: Rc<dyn Fn(PageEvent)> = Rc::new(on_event);
        let reports = on_event.clone();
        let links = on_event.clone();
        let html = Arc::new(Mutex::new(html.to_owned()));
        let served = html.clone();
        let view = wry::WebViewBuilder::new()
            .with_asynchronous_custom_protocol(
                origin.scheme.to_owned(),
                move |_, request, responder| {
                    respond(
                        origin,
                        &served,
                        &assets,
                        request.uri().path(),
                        move |response| responder.respond(response),
                    )
                },
            )
            .with_url(origin.url)
            .with_navigation_handler(move |url| {
                let own = (origin.is_page)(&url);
                if !own {
                    links(PageEvent::Link(url));
                }
                own
            })
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_initialization_script(format!("{BRIDGE}\n{script}"))
            .with_ipc_handler(move |request| {
                if let Some(event) = page_event(request.body()) {
                    reports(event);
                }
            })
            // WebKitGTK paints nothing into a child it created hidden.
            .with_visible(cfg!(target_os = "linux"))
            .with_bounds(wry::Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(1.0, 1.0).into(),
            })
            .build_as_child(&parent)
            .map_err(|error| Error::Engine(error.to_string()))?;
        #[cfg(target_os = "macos")]
        let delivered = monitor::Delivered::default();
        #[cfg(target_os = "macos")]
        let _monitor = monitor::install(
            // SAFETY: the page is an `NSView`.
            unsafe { Retained::cast_unchecked(view.webview()) },
            on_event,
            on_key,
            delivered.clone(),
        );
        #[cfg(not(target_os = "macos"))]
        let _ = on_event;
        Ok(Self {
            view,
            origin,
            html,
            #[cfg(target_os = "macos")]
            _monitor,
            #[cfg(target_os = "macos")]
            delivered,
            shown: Cell::new(None),
        })
    }

    pub(crate) fn focus(&self) {
        let _ = self.view.focus();
    }

    pub(crate) fn blur(&self) {
        let _ = self.view.focus_parent();
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn edit(&self, edit: Edit) {
        use objc2::sel;
        use objc2_app_kit::NSApplication;
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        let action = match edit {
            Edit::Cut => sel!(cut:),
            Edit::Copy => sel!(copy:),
            Edit::Paste => sel!(paste:),
            Edit::SelectAll => sel!(selectAll:),
            // Sending `undo:` or `redo:` to the page raises an Objective-C
            // exception, which unwinds through the caller.
            Edit::Undo | Edit::Redo => {
                self.evaluate(edit.script());
                return;
            }
        };
        let page = self.view.webview();
        // SAFETY: the action is sent to a view, which ignores what it lacks.
        let done = unsafe {
            NSApplication::sharedApplication(mtm).sendAction_to_from(action, Some(&page), None)
        };
        // The page does not take every action natively.
        if !done {
            self.evaluate(edit.script());
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(crate) fn edit(&self, edit: Edit) {
        self.evaluate(edit.script());
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn replay(&self, key: &Key) {
        if let Some(event) = &key.event {
            monitor::deliver(&self.delivered, &self.view.webview(), event);
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(crate) fn replay(&self, _: &Key) {}

    #[cfg(target_os = "macos")]
    pub(crate) fn snapshot(&self, done: impl FnOnce(Option<Snapshot>) + 'static) {
        use std::cell::RefCell;

        use block2::RcBlock;
        use objc2_app_kit::NSImage;
        use objc2_foundation::NSError;

        let done = RefCell::new(Some(done));
        let block = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            // SAFETY: WebKit hands a valid image or null.
            let tiff = unsafe { image.as_ref() }
                .and_then(|image| image.TIFFRepresentation())
                .map(|data| Snapshot {
                    bytes: data.to_vec(),
                    format: SnapshotFormat::Tiff,
                });
            if let Some(done) = done.borrow_mut().take() {
                done(tiff);
            }
        });
        // SAFETY: the page is the WKWebView wry created, on the main thread.
        unsafe {
            self.view
                .webview()
                .takeSnapshotWithConfiguration_completionHandler(None, &block);
        }
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn snapshot(&self, done: impl FnOnce(Option<Snapshot>) + 'static) {
        use webview2_com::CapturePreviewCompletedHandler;
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
        use windows::Win32::UI::Shell::SHCreateMemStream;
        use wry::WebViewExtWindows as _;

        // SAFETY: passing `None` creates an empty in-memory COM stream.
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
            done(None);
            return;
        };
        let done = std::cell::RefCell::new(Some(done));
        let finish = move |png: Option<Vec<u8>>| {
            if let Some(done) = done.borrow_mut().take() {
                done(png.map(|bytes| Snapshot {
                    bytes,
                    format: SnapshotFormat::Png,
                }));
            }
        };
        let finish = Rc::new(finish);
        let finished = finish.clone();
        let captured = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            finished(result.ok().and_then(|()| read_stream(&captured)));
            Ok(())
        }));
        // SAFETY: the page and the stream outlive the call, and WebView2 calls
        // the handler on this thread.
        let started = unsafe {
            self.view.webview().CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        };
        if started.is_err() {
            finish(None);
        }
    }

    /// X11 pages take no snapshots yet.
    #[cfg(target_os = "linux")]
    pub(crate) fn snapshot(&self, done: impl FnOnce(Option<Snapshot>) + 'static) {
        done(None);
    }

    pub(crate) fn load_html(&self, html: &str) {
        *self.html.lock().unwrap_or_else(|e| e.into_inner()) = html.to_owned();
        if let Err(error) = self.view.load_url(self.origin.url) {
            tracing::warn!(%error, "web view could not load its page");
        }
    }

    pub(crate) fn evaluate(&self, script: &str) {
        if let Err(error) = self.view.evaluate_script(script) {
            tracing::warn!(%error, "web view could not run a script");
        }
    }

    pub(crate) fn set_zoom(&self, factor: f64) {
        if let Err(error) = self.view.zoom(factor) {
            tracing::warn!(%error, "web view could not zoom");
        }
    }

    pub(crate) fn show(&self, frame: Option<Frame>, scale: f64) {
        let previous = self.shown.replace(frame);
        if previous == frame {
            return;
        }
        let Some(frame) = frame else {
            let _ = self.view.set_visible(false);
            return;
        };
        let rect = frame.rect;
        #[cfg(target_os = "linux")]
        let scale = scale / linux::gtk_scale();
        #[cfg(not(target_os = "linux"))]
        let scale = {
            let _ = scale;
            1.0
        };
        let _ = self.view.set_bounds(wry::Rect {
            position: LogicalPosition::new(rect.x * scale, rect.y * scale).into(),
            size: LogicalSize::new(rect.width * scale, rect.height * scale).into(),
        });
        if previous.is_none_or(|previous| {
            (previous.corners, previous.radius) != (frame.corners, frame.radius)
        }) {
            self.round(frame);
        }
        if previous.is_none() {
            let _ = self.view.set_visible(true);
        }
    }

    /// Windows and X11 child views have no layer to round; they stay square.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn round(&self, _: Frame) {}

    #[cfg(target_os = "macos")]
    fn round(&self, frame: Frame) {
        let page = self.view.webview();
        page.setWantsLayer(true);
        let Some(layer) = page.layer() else {
            return;
        };
        // The page is a flipped view: its layer's y axis points down.
        let corners = frame.corners;
        let mut mask = CACornerMask::empty();
        for (rounded, corner) in [
            (corners.top_left, CACornerMask::LayerMinXMinYCorner),
            (corners.top_right, CACornerMask::LayerMaxXMinYCorner),
            (corners.bottom_right, CACornerMask::LayerMaxXMaxYCorner),
            (corners.bottom_left, CACornerMask::LayerMinXMaxYCorner),
        ] {
            if rounded {
                mask |= corner;
            }
        }
        let radius = if mask.is_empty() { 0. } else { frame.radius };
        layer.setCornerRadius(radius);
        layer.setMaskedCorners(mask);
        layer.setMasksToBounds(radius > 0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: Origin = Origin {
        scheme: "knot",
        url: "knot://page/",
        content_security_policy: "default-src knot:",
        is_page: |url| url == "knot://page/",
    };

    #[test]
    fn the_document_carries_its_policy_and_other_paths_are_missing() {
        let html = Mutex::new("<p>hi".to_owned());
        let assets: Assets = Arc::new(|path, reply| {
            reply((path == "/assets/a.js").then(|| (b"1".to_vec(), "text/javascript")))
        });
        let get = |path: &str| {
            let (sender, receiver) = std::sync::mpsc::channel();
            respond(ORIGIN, &html, &assets, path, move |response| {
                sender.send(response).unwrap()
            });
            receiver.recv().unwrap()
        };
        let page = get("/");
        assert_eq!(page.status(), 200);
        assert_eq!(
            page.headers()["content-security-policy"],
            "default-src knot:"
        );
        assert_eq!(page.body().as_ref(), b"<p>hi");
        assert_eq!(get("/other").status(), 404);
        let asset = get("/assets/a.js");
        assert_eq!(asset.status(), 200);
        assert_eq!(asset.headers()["content-type"], "text/javascript");
        assert_eq!(asset.body().as_ref(), b"1");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_stream_is_read_whole_from_its_start() {
        use windows::Win32::System::Com::STREAM_SEEK_END;
        use windows::Win32::UI::Shell::SHCreateMemStream;

        let bytes: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
        // SAFETY: `SHCreateMemStream` copies `bytes` into a new in-memory stream.
        let stream = unsafe { SHCreateMemStream(Some(&bytes)) }.unwrap();
        // SAFETY: `stream` is a live COM stream and the new-position out pointer is optional.
        unsafe { stream.Seek(0, STREAM_SEEK_END, None) }.unwrap();
        assert_eq!(read_stream(&stream), Some(bytes));
    }
}
