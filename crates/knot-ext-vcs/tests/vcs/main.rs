//! `@knot/vcs` and its backends, run in the launched product.

mod blame;
mod branches;
mod changes;
mod commit;
mod compare;
mod contracts;
mod current_line;
mod decorations;
mod diffhunks;
mod fake;
mod git;
mod gutter;
mod log;
mod log_view;
mod output;
mod panel;
mod popup;
mod probe;
mod r#ref;
mod remotes;
mod repo;
mod staging;
mod stash;
mod status;
mod watch;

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

/// The rows of the Changes tree of a lone repository, below its header.
pub(crate) fn change_rows(
    tree: &knot::test_support::TestTree,
    cx: &mut gpui::TestAppContext,
) -> Vec<String> {
    tree.labels(cx).into_iter().skip(1).collect()
}

/// The extensions wait this long after an edit before comparing.
pub(crate) const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(150);
