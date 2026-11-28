//! The application's window title prefixes, shared by every window. The
//! composition rules live in [`knot_model::window_title`].

use gpui::Global;
use knot_protocol::{ExtensionId, ExtensionLifecycleId};

pub(crate) use knot_model::window_title::*;

#[derive(Default)]
pub(crate) struct ApplicationWindowTitles(pub(crate) WindowTitles);

impl Global for ApplicationWindowTitles {}

pub(crate) fn remove_lifecycle(
    extension: ExtensionId,
    lifecycle: ExtensionLifecycleId,
    cx: &mut gpui::App,
) {
    if cx.has_global::<ApplicationWindowTitles>() {
        cx.global_mut::<ApplicationWindowTitles>()
            .0
            .remove_lifecycle(extension, lifecycle);
    }
}
