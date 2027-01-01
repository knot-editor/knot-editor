//! Controls through which tests drive and observe the About window.

use super::*;

/// The About window, while one is open.
pub(in crate::app::product) fn about_window(cx: &App) -> Option<WindowHandle<FloatingWindow>> {
    let AboutWindow(window) = cx.try_global::<AboutWindow>()?;
    cx.windows().contains(&(*window).into()).then_some(*window)
}
