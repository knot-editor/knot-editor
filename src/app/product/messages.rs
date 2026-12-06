//! A window's transient message: the one-line outcome of a command, which
//! hides on its own.
//!
//! The window owns its current message and a timeout task, revalidated by the
//! message's generation, so a timeout for a replaced message does nothing.

use std::time::Duration;

use super::*;
use crate::app::settings;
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
            Placement::StatusBar | Placement::Editor => self.message.current().map(str::to_owned),
            Placement::Off => None,
        }
    }
}

fn message_placement(cx: &App) -> Placement {
    Placement::parse(&settings::text(settings::MESSAGES_PLACEMENT, cx))
}
