//! Where open windows are shown: how a window appears, comes to the front, and
//! learns that its focus moved.

use std::any::Any;
use std::rc::Rc;

use super::*;

/// Shows windows, and stands in for a window that has no native window.
pub(super) trait WindowHost: Any {
    /// Show `window`, and report it to extensions. Startup and the window
    /// commands open every window through here.
    fn show(&self, window: Entity<KnotWindow>, options: WindowOptions, cx: &mut App);

    /// Bring the open window `window` to the front, now. A caller may hold the
    /// window but not its native window. A window whose native window is still
    /// opening stays as it is.
    fn activate(&self, window: EntityId, cx: &mut App);

    /// Knot-side focus moved in `window`, which has no native window to follow
    /// it.
    fn focus_changed(&self, window: &mut KnotWindow, cx: &mut Context<KnotWindow>);

    /// `window` ended and left the registry of open windows.
    fn ended(&self, window: EntityId);
}

pub(super) struct ApplicationWindowHost(pub(super) Rc<dyn WindowHost>);

impl Global for ApplicationWindowHost {}

pub(super) fn window_host(cx: &App) -> Rc<dyn WindowHost> {
    cx.global::<ApplicationWindowHost>().0.clone()
}

/// Shows each window in a native window, which reports its own activation and
/// focus.
pub(super) struct NativeWindows;

impl WindowHost for NativeWindows {
    fn show(&self, window: Entity<KnotWindow>, options: WindowOptions, cx: &mut App) {
        launch::show_native_window(window, options, cx).detach_and_log_err(cx);
    }

    fn activate(&self, window: EntityId, cx: &mut App) {
        if let Some(native_window) = native_window(window, cx) {
            let _ = cx.update_window(native_window, |_, native_window, _| {
                native_window.activate_window()
            });
        }
    }

    fn focus_changed(&self, _: &mut KnotWindow, _: &mut Context<KnotWindow>) {}

    fn ended(&self, _: EntityId) {}
}
