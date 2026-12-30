//! The startup milestone of the focused window's first frame, and the switch
//! that quits once launch has painted so a launch can be timed to
//! completion. The other milestones are [`knot_model::perf`] events.

use std::{collections::HashSet, ffi::OsStr};

use gpui::{App, AppContext as _, EntityId, Global, Window};

/// The environment variable that quits Knot once the focused window has
/// painted its first frame and the files launch named have shown: any value
/// but empty or `0`.
const QUIT_VARIABLE: &str = "KNOT_PERF_QUIT";

/// The quit switch, read from the environment once at startup, and what
/// launch still has to paint before it quits.
#[derive(Default)]
pub(crate) struct ApplicationPerf {
    quit_after_first_frame: bool,
    window_painted: bool,
    /// The resource URIs of the files launch named that no frame showed yet.
    documents: HashSet<String>,
    /// The resource URIs of the documents a frame showed before launch
    /// committed its windows, as restored ones do.
    shown_early: HashSet<String>,
    committed: bool,
    /// The window whose first frame is logged once its native window opens.
    awaiting: Option<EntityId>,
    quitting: bool,
}

impl Global for ApplicationPerf {}

impl ApplicationPerf {
    pub(crate) fn from_environment() -> Self {
        Self::quitting_after_first_frame(quit_requested(std::env::var_os(QUIT_VARIABLE).as_deref()))
    }

    pub(crate) fn quitting_after_first_frame(quit: bool) -> Self {
        Self {
            quit_after_first_frame: quit,
            ..Self::default()
        }
    }

    /// Launch committed its windows and waits for `documents`.
    fn commit(&mut self, documents: Vec<String>) {
        let shown = std::mem::take(&mut self.shown_early);
        self.documents = documents
            .into_iter()
            .filter(|document| !shown.contains(document))
            .collect();
        self.committed = true;
    }

    fn document_shown(&mut self, document: &str) {
        if self.committed {
            self.documents.remove(document);
        } else {
            self.shown_early.insert(document.to_owned());
        }
    }

    /// Whether everything launch waits for has painted, the first time it
    /// has; then quitting starts.
    fn start_quit(&mut self) -> bool {
        let ready = self.quit_after_first_frame
            && self.window_painted
            && self.documents.is_empty()
            && !self.quitting;
        self.quitting |= ready;
        ready
    }
}

fn quit_requested(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// Log the first frame `window` paints once launch has committed its windows
/// and its native window has opened. With the quit switch set, quit once that
/// frame and a frame showing each of `documents`, the resource URIs of the
/// files launch named, have painted.
pub(crate) fn after_first_frame(window: EntityId, documents: Vec<String>, cx: &mut App) {
    if !cx.has_global::<ApplicationPerf>() {
        return;
    }
    cx.global_mut::<ApplicationPerf>().commit(documents);
    // A restored window's native window is already open.
    match crate::app::product::native_window(window, cx) {
        Some(native_window) => {
            let _ = cx.update_window(native_window, |_, native_window, _| {
                watch_next_frame(native_window)
            });
        }
        None => cx.global_mut::<ApplicationPerf>().awaiting = Some(window),
    }
}

/// Watch the first frame of `window`, whose native window has just opened,
/// when launch awaits it.
pub(crate) fn window_attached(window: EntityId, native_window: &mut Window, cx: &mut App) {
    if cx
        .try_global::<ApplicationPerf>()
        .is_none_or(|perf| perf.awaiting != Some(window))
    {
        return;
    }
    cx.global_mut::<ApplicationPerf>().awaiting = None;
    watch_next_frame(native_window);
}

fn watch_next_frame(native_window: &mut Window) {
    native_window.on_next_frame(|_, cx| {
        knot_model::perf::milestone("first frame painted");
        cx.global_mut::<ApplicationPerf>().window_painted = true;
        quit_when_painted(cx);
    });
}

/// Note that a frame showed the document of resource `document`.
pub(crate) fn document_shown(document: &str, cx: &mut App) {
    if cx.has_global::<ApplicationPerf>() {
        cx.global_mut::<ApplicationPerf>().document_shown(document);
        quit_when_painted(cx);
    }
}

/// Stop waiting for a frame showing `document`, a file launch named that
/// failed to open or that the next file opened in its window may cover.
pub(crate) fn document_skipped(document: &str, cx: &mut App) {
    if cx.has_global::<ApplicationPerf>() {
        cx.global_mut::<ApplicationPerf>()
            .documents
            .remove(document);
        quit_when_painted(cx);
    }
}

fn quit_when_painted(cx: &mut App) {
    if cx.global_mut::<ApplicationPerf>().start_quit() {
        crate::app::extensions::host::quit_after_storage(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_switch_takes_any_value_but_empty_or_zero() {
        assert!(!quit_requested(None));
        assert!(!quit_requested(Some(OsStr::new(""))));
        assert!(!quit_requested(Some(OsStr::new("0"))));
        assert!(quit_requested(Some(OsStr::new("1"))));
        assert!(quit_requested(Some(OsStr::new("yes"))));
    }

    #[test]
    fn quit_starts_once_the_window_and_every_launch_document_painted() {
        let mut perf = ApplicationPerf::quitting_after_first_frame(true);
        perf.documents.insert("file:///a".into());
        perf.window_painted = true;
        assert!(!perf.start_quit());
        perf.documents.clear();
        assert!(perf.start_quit());
        assert!(!perf.start_quit(), "quit starts once");

        let mut perf = ApplicationPerf::quitting_after_first_frame(false);
        perf.window_painted = true;
        assert!(!perf.start_quit());
    }

    #[test]
    fn launch_does_not_wait_for_a_document_shown_before_it_committed() {
        let mut perf = ApplicationPerf::quitting_after_first_frame(true);
        perf.document_shown("file:///restored");
        perf.commit(vec!["file:///restored".into(), "file:///new".into()]);
        perf.window_painted = true;
        assert!(!perf.start_quit());
        perf.document_shown("file:///new");
        assert!(perf.start_quit());
    }
}
