//! `@knot/vcs` and its backends, run in the launched product.

mod branches;
mod changes;
mod commit;
mod compare;
mod contracts;
mod decorations;
mod diff;
mod diffhunks;
mod git;
mod gutter;
mod popup;
mod r#ref;
mod remotes;
mod stash;
mod status;

/// The original and modified texts of the diff's composite tab, if one is open.
pub(crate) fn texts(
    window: &knot::test_support::TestWindow,
    cx: &mut gpui::TestAppContext,
) -> Vec<(String, String)> {
    if window.composite_titles(cx).is_empty() {
        return Vec::new();
    }
    let [original, modified] = <[_; 2]>::try_from(window.composite_editors(cx))
        .ok()
        .unwrap();
    vec![(original.text, modified.text)]
}

/// Waits for `ready`, moving the clock on so the debounce of an edit elapses:
/// the test clock otherwise moves only while something blocks on it.
#[track_caller]
pub(crate) fn wait_past_debounce(
    cx: &mut gpui::TestAppContext,
    mut ready: impl FnMut(&mut gpui::TestAppContext) -> bool,
) {
    knot::test_support::wait_until(cx, |cx| {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        ready(cx)
    });
}
