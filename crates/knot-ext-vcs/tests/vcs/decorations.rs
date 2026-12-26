//! File status painted on document tabs, over the fake backend.
use gpui::TestAppContext;

use super::fake::Repository;
use knot::test_support::wait_until_eq;

#[gpui::test]
fn a_document_tab_takes_the_color_of_its_file(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[("a.txt", "b\n")], false, &[], cx);
    repository.set_status(&[("Unstaged", &[("a.txt", "modified")])], cx);
    let window = &repository.window;
    window.open_path(&repository.root().join("a.txt"), cx);
    wait_until_eq(
        cx,
        |cx| window.resource_decoration(&repository.file("a.txt"), cx),
        Some((Some("vcs.modified".to_owned()), Some("Modified".to_owned()))),
    );

    repository.set_status(&[], cx);
    wait_until_eq(
        cx,
        |cx| window.resource_decoration(&repository.file("a.txt"), cx),
        None,
    );
}
