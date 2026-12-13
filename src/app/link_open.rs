//! How pointer input opens links: the modifier that arms them and the opener
//! views call, which tests replace.

use std::rc::Rc;

use gpui::{App, Global, Modifiers};

/// Opens a link's URL.
pub(crate) type LinkOpener = Rc<dyn Fn(&str, &mut App)>;

/// The platform browser.
pub(crate) fn browser_opener() -> LinkOpener {
    Rc::new(|uri, cx| cx.open_url(uri))
}

/// The opener extensions' `workbench.openExternal` uses; tests install their
/// own, and without one the platform browser opens the URL.
pub(crate) struct ExternalOpener(pub LinkOpener);

impl Global for ExternalOpener {}

/// Open `url` through the installed `ExternalOpener`.
pub(crate) fn open_external(url: &str, cx: &mut App) {
    let opener = cx
        .try_global::<ExternalOpener>()
        .map_or_else(browser_opener, |opener| opener.0.clone());
    opener(url, cx);
}

/// Command-click on macOS and Control-click elsewhere open links; Shift
/// selects instead.
pub(crate) fn link_modifier(modifiers: Modifiers) -> bool {
    !modifiers.shift
        && if cfg!(target_os = "macos") {
            modifiers.platform
        } else {
            modifiers.control
        }
}
