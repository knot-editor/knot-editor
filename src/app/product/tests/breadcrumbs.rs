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

/// A window in `mem://product/` whose `src/main.txt` is open.
fn dropdown_fixture(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    for file in ["src/main.txt", "src/lib.txt", "src/Zed.txt", "README.txt"] {
        provider
            .seed_file(
                ResourceUri::parse(&format!("mem://product/{file}")).unwrap(),
                b"text",
            )
            .unwrap();
    }
    provider
        .seed_directory(ResourceUri::parse("mem://product/src/util").unwrap())
        .unwrap();
    cx.set_global(ApplicationFileSystems(filesystems));
    let (window, native_window) = empty_product_window(&documents, cx);
    window.update(cx, |window, cx| {
        window.install_workspace(ResourceUri::parse("mem://product/").unwrap(), cx);
        window.ensure_test_tool(true, cx);
    });
    settle(cx);
    open(&window, native_window, "mem://product/src/main.txt", cx);
    cx.update_window(native_window, |_, window, _| window.activate_window())
        .unwrap();
    (window, native_window)
}

fn click_segment(
    native_window: gpui::AnyWindowHandle,
    selector: &'static str,
    cx: &mut TestAppContext,
) {
    let center = bounds(native_window, selector, cx)
        .expect("the segment is laid out")
        .center();
    VisualTestContext::from_window(native_window, cx).simulate_click(center, Modifiers::default());
    settle(cx);
}

fn rows(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<String> {
    cx.read(|cx| {
        let Some(dropdown) = window.read(cx).breadcrumb_dropdown.as_ref() else {
            return Vec::new();
        };
        (0..dropdown.list.visible().len())
            .map(|index| dropdown.list.entry(index).unwrap().entry.name.clone())
            .collect()
    })
}

fn selected_row(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Option<String> {
    cx.read(|cx| {
        let dropdown = window.read(cx).breadcrumb_dropdown.as_ref()?;
        Some(dropdown.list.selected_entry()?.entry.name.clone())
    })
}

fn press(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    keys: &str,
    cx: &mut TestAppContext,
) {
    cx.refresh().unwrap();
    cx.simulate_keystrokes(native_window, keys);
    crate::app::product::driver::settle_window(window, cx);
}

fn focus(window: &Entity<KnotWindow>, cx: &TestAppContext) -> crate::app::product::Focus {
    cx.read(|cx| window.read(cx).focus)
}

/// The number of panes, and of the focused pane the number of tabs and
/// whether its active tab is a preview.
fn layout(window: &Entity<KnotWindow>, cx: &TestAppContext) -> (usize, usize, bool) {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let pane = workbench.focused_pane().unwrap();
        (
            workbench.panes().len(),
            pane.tabs().len(),
            pane.active_tab().is_preview(),
        )
    })
}

fn active_uri(window: &Entity<KnotWindow>, cx: &TestAppContext) -> String {
    cx.read(|cx| {
        let document = window
            .read(cx)
            .workbench
            .read(cx)
            .focused_pane()
            .unwrap()
            .active_tab()
            .document_id()
            .unwrap();
        cx.global::<crate::app::documents::ApplicationDocuments>()
            .0
            .read(cx)
            .get(document)
            .unwrap()
            .resource_uri()
            .unwrap()
            .to_string()
    })
}

#[gpui::test]
fn a_folder_segment_lists_its_entries_and_the_file_segment_selects_the_file(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = dropdown_fixture(cx);
    assert!(rows(&window, cx).is_empty());

    click_segment(native_window, "breadcrumb-0", cx);
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Popup);
    assert_eq!(
        rows(&window, cx),
        ["src", "invalid.txt", "notes.txt", "README.txt"]
    );
    assert!(bounds(native_window, "breadcrumb-dropdown", cx).is_some());
    assert!(bounds(native_window, "picker-row-1", cx).is_some());

    // Escape closes the list and returns focus to the text.
    press(&window, native_window, "escape", cx);
    assert!(rows(&window, cx).is_empty());
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);

    click_segment(native_window, "breadcrumb-2", cx);
    assert_eq!(
        rows(&window, cx),
        ["util", "lib.txt", "main.txt", "Zed.txt"]
    );
    assert_eq!(selected_row(&window, cx).as_deref(), Some("main.txt"));
}

#[gpui::test]
fn typing_filters_rows_and_escape_clears_the_query_before_closing(cx: &mut TestAppContext) {
    let (window, native_window) = dropdown_fixture(cx);
    click_segment(native_window, "breadcrumb-2", cx);

    press(&window, native_window, "z e", cx);
    assert_eq!(rows(&window, cx), ["Zed.txt"]);
    assert!(bounds(native_window, "breadcrumb-query", cx).is_some());
    press(&window, native_window, "backspace backspace", cx);
    assert_eq!(rows(&window, cx).len(), 4);

    press(&window, native_window, "l i b", cx);
    assert_eq!(rows(&window, cx), ["lib.txt"]);
    press(&window, native_window, "escape", cx);
    assert_eq!(
        rows(&window, cx).len(),
        4,
        "the first Escape clears the query"
    );
    press(&window, native_window, "down", cx);
    assert_eq!(selected_row(&window, cx).as_deref(), Some("lib.txt"));
    press(&window, native_window, "escape", cx);
    assert!(rows(&window, cx).is_empty());
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);
}

#[gpui::test]
fn enter_opens_the_file_as_a_preview_and_shift_enter_splits(cx: &mut TestAppContext) {
    let (window, native_window) = dropdown_fixture(cx);
    let (panes, tabs, _) = layout(&window, cx);

    click_segment(native_window, "breadcrumb-2", cx);
    press(&window, native_window, "up", cx);
    assert_eq!(selected_row(&window, cx).as_deref(), Some("lib.txt"));
    // A folder row does nothing yet.
    press(&window, native_window, "up enter", cx);
    assert_eq!(selected_row(&window, cx).as_deref(), Some("util"));
    press(&window, native_window, "down enter", cx);
    assert!(rows(&window, cx).is_empty());
    assert_eq!(active_uri(&window, cx), "mem://product/src/lib.txt");
    assert_eq!(layout(&window, cx), (panes, tabs + 1, true));
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);

    click_segment(native_window, "breadcrumb-2", cx);
    press(&window, native_window, "z e shift-enter", cx);
    assert!(rows(&window, cx).is_empty());
    assert_eq!(active_uri(&window, cx), "mem://product/src/Zed.txt");
    let (split_panes, split_tabs, preview) = layout(&window, cx);
    assert_eq!(split_panes, panes + 1);
    assert_eq!(split_tabs, 1);
    assert!(!preview);
}

#[gpui::test]
fn a_listing_after_the_dropdown_closed_changes_nothing(cx: &mut TestAppContext) {
    let (window, native_window) = dropdown_fixture(cx);
    click_segment(native_window, "breadcrumb-2", cx);
    let generation = cx.read(|cx| window.read(cx).breadcrumb_generation);
    press(&window, native_window, "escape", cx);
    window.update(cx, |window, cx| {
        window.apply_breadcrumb_listing(generation, Ok(Vec::new()), cx)
    });
    assert!(cx.read(|cx| window.read(cx).breadcrumb_dropdown.is_none()));

    // A listing of an earlier dropdown does not reach a newer one.
    click_segment(native_window, "breadcrumb-0", cx);
    window.update(cx, |window, cx| {
        window.apply_breadcrumb_listing(generation, Ok(Vec::new()), cx)
    });
    assert_eq!(
        rows(&window, cx),
        ["src", "invalid.txt", "notes.txt", "README.txt"]
    );

    // An outside click dismisses it.
    VisualTestContext::from_window(native_window, cx)
        .simulate_click(gpui::point(px(700.), px(500.)), Modifiers::default());
    settle(cx);
    assert!(rows(&window, cx).is_empty());
}
