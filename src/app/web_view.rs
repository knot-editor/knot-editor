//! A web view a package creates and places in a layout.
//!
//! The view knows nothing of its content: it holds the HTML its package set,
//! the messages posted to the page, and the channel that carries the page's
//! events back to the package. A layout shows it in at most one place at a
//! time; the layout that shows it holds its placement. Until the view has a
//! native page it paints a placeholder.

use std::rc::{Rc, Weak};

use futures::channel::mpsc::UnboundedSender;
use gpui::{prelude::*, *};

use super::convert::ThemePaint as _;
use super::theme::{color, theme};

/// What the page sends its package.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub(crate) enum WebEvent {
    /// A message the page posted, as JSON text.
    Message(String),
    /// A link the user followed in the page.
    Link(String),
}

pub(crate) struct WebView {
    html: String,
    /// Messages posted to the page, as JSON text, in order.
    posted: Vec<String>,
    /// Where the page's events go; none once the package ended the view.
    events: Option<UnboundedSender<WebEvent>>,
    /// The layout that shows the view, while one does.
    placement: Weak<()>,
    focus: FocusHandle,
}

impl WebView {
    pub(crate) fn new(html: String, events: UnboundedSender<WebEvent>, cx: &mut App) -> Self {
        Self {
            html,
            posted: Vec::new(),
            events: Some(events),
            placement: Weak::new(),
            focus: cx.focus_handle(),
        }
    }

    pub(crate) fn set_html(&mut self, html: String, cx: &mut Context<Self>) {
        self.html = html;
        cx.notify();
    }

    /// Send a message to the page, as JSON text.
    pub(crate) fn post(&mut self, message: String) {
        self.posted.push(message);
    }

    /// End the view: its page sends nothing more, and it shows that it is
    /// closed wherever a layout still holds it.
    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.events = None;
        self.posted.clear();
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
}

impl Focusable for WebView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WebView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let label = if self.is_closed() {
            "Web view closed"
        } else {
            "Web view"
        };
        div()
            .id("web-view")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.paint_color(color::EDITOR_BACKGROUND))
            .text_sm()
            .text_color(theme.paint_color(color::TEXT_MUTED))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
            )
            .child(label)
    }
}
