//! A window's transient message: the one-line outcome of a command, which
//! hides on its own.
//!
//! The window owns its current message and a timeout task, revalidated by the
//! message's generation, so a timeout for a replaced message does nothing.

use std::time::Duration;

use super::*;
use crate::app::convert::ThemePaint;
use crate::app::theme::{color, theme};
use crate::app::{design_system, settings, zoom};
use knot_model::messages::{MessageSlot, Placement};

const DEFAULT_TIMEOUT: f32 = 4.;
const MIN_TIMEOUT: f32 = 0.5;

#[derive(Default)]
pub(super) struct WindowMessage {
    slot: MessageSlot,
    timer: Option<Task<()>>,
}

impl WindowMessage {
    /// The text the status bar slot paints, if any.
    pub(super) fn current(&self) -> Option<&str> {
        self.slot.current()
    }
}

impl KnotWindow {
    /// Show `text` in this window, replacing the current message; with
    /// `messages.placement` off it shows nothing.
    pub(crate) fn show_message(&mut self, text: String, cx: &mut Context<Self>) {
        if message_placement(cx) == Placement::Off {
            return;
        }
        let generation = self.message.slot.show(text);
        let timeout = Duration::from_secs_f32(
            settings::number(settings::MESSAGES_TIMEOUT, cx)
                .unwrap_or(DEFAULT_TIMEOUT)
                .max(MIN_TIMEOUT),
        );
        self.message.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(timeout).await;
            this.update(cx, |this, cx| this.expire_message(generation, cx))
                .ok();
        }));
        cx.notify();
    }

    fn expire_message(&mut self, generation: u64, cx: &mut Context<Self>) {
        if self.message.slot.expire(generation) {
            self.message.timer = None;
            cx.notify();
        }
    }

    /// The message the status bar slot paints under the current placement.
    pub(super) fn status_bar_message(&self, cx: &App) -> Option<String> {
        match message_placement(cx) {
            Placement::StatusBar => self.message.current().map(str::to_owned),
            Placement::Editor | Placement::Off => None,
        }
    }

    /// The pill over the center card, when `messages.placement` is `editor`.
    pub(super) fn render_editor_message(&self, cx: &App) -> Option<AnyElement> {
        if message_placement(cx) != Placement::Editor {
            return None;
        }
        let text = self.message.current()?.to_owned();
        let theme = theme(cx);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(zoom::rems(design_system::message::MARGIN))
                .flex()
                .justify_center()
                .px(zoom::rems(design_system::message::MARGIN))
                .child(
                    div()
                        .id("editor-message")
                        .debug_selector(|| "editor-message".to_owned())
                        .max_w_full()
                        .px(zoom::rems(design_system::message::PADDING_X))
                        .py(zoom::rems(design_system::message::PADDING_Y))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .rounded(zoom::rems(design_system::radius::SM))
                        .border_1()
                        .border_color(theme.paint_color(color::NOTIFICATION_BORDER))
                        .bg(theme.paint_color(color::NOTIFICATION_BACKGROUND))
                        .text_color(theme.paint_color(color::NOTIFICATION_FOREGROUND))
                        .text_size(zoom::rems(design_system::chrome::STATUS_TEXT_SIZE))
                        .child(text),
                )
                .into_any_element(),
        )
    }
}

fn message_placement(cx: &App) -> Placement {
    Placement::parse(&settings::text(settings::MESSAGES_PLACEMENT, cx))
}
