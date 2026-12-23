//! The hover tooltip: a small popup with a line or more of text, shown through
//! gpui's element `.tooltip()` hook.

use crate::app::prepaint::PrepaintExt as _;
use gpui::{prelude::*, *};

use super::convert::ThemePaint as _;
use super::design_system::{self, tooltip as tokens};
use super::theme::{color, theme};
use super::zoom;

/// The builder an element's `.tooltip()` takes to show `text`.
pub(crate) fn tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        let text = self.0.clone();
        // The wrapper's padding keeps the card clear of the pointer.
        div().p(zoom::rems(tokens::OFFSET)).child(
            // The card reports itself, border included, over web pages.
            div().on_prepaint(super::web_view::overlay).child(
                div()
                    .debug_selector(move || format!("tooltip: {text}"))
                    .px(zoom::rems(tokens::PADDING_X))
                    .py(zoom::rems(tokens::PADDING_Y))
                    .rounded(zoom::rems(tokens::RADIUS))
                    .border(zoom::rems(design_system::size::LINE))
                    .border_color(theme.paint_color(color::BORDER))
                    .bg(theme.paint_color(color::POPOVER_BACKGROUND))
                    .text_color(theme.paint_color(color::TEXT))
                    .text_size(zoom::rems(tokens::TEXT_SIZE))
                    .shadow_md()
                    .child(self.0.clone()),
            ),
        )
    }
}

#[cfg(test)]
mod tests;
