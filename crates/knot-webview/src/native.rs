//! Pages as wry child views of the window: WKWebView on macOS, WebView2 on
//! Windows, WebKitGTK on X11.

use std::cell::Cell;

#[cfg(target_os = "macos")]
use objc2_quartz_core::CACornerMask;
use raw_window_handle::HasWindowHandle;
#[cfg(target_os = "macos")]
use wry::WebViewExtMacOS as _;
use wry::dpi::{LogicalPosition, LogicalSize};

use crate::{BRIDGE, Error, Frame, PageEvent, page_event};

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
            // WebKit's DMA-BUF renderer cannot allocate buffers for a child
            // window under XWayland and leaves it unpainted.
            if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
                // SAFETY: this runs on the foreground thread before GTK and
                // WebKit start, which are the only readers.
                unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
            }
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

pub(crate) struct Page {
    view: wry::WebView,
    /// The frame the page shows in, or none while hidden.
    shown: Cell<Option<Frame>>,
}

impl Page {
    pub(crate) fn new(
        parent: &impl HasWindowHandle,
        html: &str,
        on_event: impl Fn(PageEvent) + 'static,
    ) -> Result<Self, Error> {
        #[cfg(target_os = "linux")]
        let parent = linux::parent(parent)?;
        let view = wry::WebViewBuilder::new()
            .with_html(html)
            .with_initialization_script(BRIDGE)
            .with_ipc_handler(move |request| {
                if let Some(event) = page_event(request.body()) {
                    on_event(event);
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
        Ok(Self {
            view,
            shown: Cell::new(None),
        })
    }

    pub(crate) fn load_html(&self, html: &str) {
        if let Err(error) = self.view.load_html(html) {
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
