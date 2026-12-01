//! The breadcrumb strip above the text of a file's editor.
use super::operations::empty_product_window;
use super::*;
use crate::app::settings::BREADCRUMBS_VISIBLE;
use crate::test_support::settle;

fn bounds(
    native_window: gpui::AnyWindowHandle,
    selector: &'static str,
    cx: &mut TestAppContext,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    settle(cx);
    cx.update_window(native_window, |_, window, cx| window.draw(cx).clear(cx))
        .unwrap();
    VisualTestContext::from_window(native_window, cx).debug_bounds(selector)
}

fn open(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    uri: &str,
    cx: &mut TestAppContext,
) {
    let uri = ResourceUri::parse(uri).unwrap();
    cx.update_window(native_window, |_, _, cx| {
        window.update(cx, |window, cx| window.open_from_test_tool(uri, false, cx))
    })
    .unwrap();
    settle(cx);
}

#[gpui::test]
fn a_files_editor_lays_out_the_strip_and_an_untitled_one_does_not(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    provider
        .seed_file(
            ResourceUri::parse("mem://product/src/main.txt").unwrap(),
            b"text",
        )
        .unwrap();
    cx.set_global(ApplicationFileSystems(filesystems));
    let (window, native_window) = empty_product_window(&documents, cx);
    window.update(cx, |window, cx| {
        window.install_workspace(ResourceUri::parse("mem://product/").unwrap(), cx);
        window.ensure_test_tool(true, cx);
    });
    settle(cx);

    assert!(bounds(native_window, "breadcrumbs", cx).is_none());

    open(&window, native_window, "mem://product/src/main.txt", cx);
    let strip = bounds(native_window, "breadcrumbs", cx).expect("the strip is laid out");
    let root = bounds(native_window, "breadcrumb-0", cx).unwrap();
    let folder = bounds(native_window, "breadcrumb-1", cx).unwrap();
    let file = bounds(native_window, "breadcrumb-2", cx).unwrap();
    assert!(root.right() <= folder.left() && folder.right() <= file.left());
    assert!(strip.contains(&file.center()));
    assert!(bounds(native_window, "breadcrumb-3", cx).is_none());

    // Toggle Breadcrumbs flips the setting and the strip leaves the layout.
    assert!(cx.read(|cx| crate::app::settings::boolean(BREADCRUMBS_VISIBLE, cx)));
    let execution =
        dispatch_product_command(&window, native_window, "workbench.toggle-breadcrumbs", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
    assert!(!cx.read(|cx| crate::app::settings::boolean(BREADCRUMBS_VISIBLE, cx)));
    assert!(bounds(native_window, "breadcrumbs", cx).is_none());
}
