//! Pages as wry child views of the window: WKWebView on macOS, WebView2 on
//! Windows.

use std::cell::Cell;

#[cfg(target_os = "macos")]
use objc2_quartz_core::CACornerMask;
use raw_window_handle::HasWindowHandle;
#[cfg(target_os = "macos")]
use wry::WebViewExtMacOS as _;
use wry::dpi::{LogicalPosition, LogicalSize};

use crate::{BRIDGE, Error, Frame, PageEvent, page_event};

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
        let view = wry::WebViewBuilder::new()
            .with_html(html)
            .with_initialization_script(BRIDGE)
            .with_ipc_handler(move |request| {
                if let Some(event) = page_event(request.body()) {
                    on_event(event);
                }
            })
            .with_visible(false)
            .with_bounds(wry::Rect::default())
            .build_as_child(parent)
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

    pub(crate) fn show(&self, frame: Option<Frame>) {
        let previous = self.shown.replace(frame);
        if previous == frame {
            return;
        }
        let Some(frame) = frame else {
            let _ = self.view.set_visible(false);
            return;
        };
        let rect = frame.rect;
        let _ = self.view.set_bounds(wry::Rect {
            position: LogicalPosition::new(rect.x, rect.y).into(),
            size: LogicalSize::new(rect.width, rect.height).into(),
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

    /// Windows child views have no layer to round; they stay square.
    #[cfg(target_os = "windows")]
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
