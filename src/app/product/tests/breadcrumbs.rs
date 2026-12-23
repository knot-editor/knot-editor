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

fn set_icons(value: bool, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<crate::app::settings::ApplicationSettings>();
        cx.global_mut::<crate::app::settings::ApplicationSettings>()
            .0
            .set(
                crate::app::settings::BREADCRUMBS_ICONS,
                value.into(),
                crate::app::settings::SettingsScope::default(),
            )
            .unwrap();
    });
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

    // Each segment has an icon before its label until the setting is off.
    for index in 0..3 {
        let icon = bounds(
            native_window,
            [
                "breadcrumb-icon-0",
                "breadcrumb-icon-1",
                "breadcrumb-icon-2",
            ][index],
            cx,
        )
        .expect("the segment has an icon");
        let segment = bounds(
            native_window,
            ["breadcrumb-0", "breadcrumb-1", "breadcrumb-2"][index],
            cx,
        )
        .unwrap();
        assert!(icon.left() >= segment.left() && icon.right() < segment.right());
    }
    set_icons(false, cx);
    assert!(bounds(native_window, "breadcrumb-icon-0", cx).is_none());
    set_icons(true, cx);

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
    dropdown_fixture_with(&[], cx)
}

/// The fixture with more `files` in the workspace.
fn dropdown_fixture_with(
    files: &[String],
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    for directory in ["src/util", "src/util/inner"] {
        provider
            .seed_directory(ResourceUri::parse(&format!("mem://product/{directory}")).unwrap())
            .unwrap();
    }
    for file in [
        "src/main.txt",
        "src/lib.txt",
        "src/Zed.txt",
        "src/util/deep.txt",
        "README.txt",
    ]
    .into_iter()
    .chain(files.iter().map(String::as_str))
    {
        provider
            .seed_file(
                ResourceUri::parse(&format!("mem://product/{file}")).unwrap(),
                b"text",
            )
            .unwrap();
    }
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

/// The row names of every list of the dropdown, outermost first.
fn levels(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<Vec<String>> {
    cx.read(|cx| {
        let Some(dropdown) = window.read(cx).list_dropdown.as_ref() else {
            return Vec::new();
        };
        dropdown
            .list
            .levels()
            .iter()
            .map(|list| {
                (0..list.visible().len())
                    .map(|index| list.entry(index).unwrap().name().to_owned())
                    .collect()
            })
            .collect()
    })
}

/// The row names of the innermost list.
fn rows(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<String> {
    levels(window, cx).pop().unwrap_or_default()
}

fn selected_row(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Option<String> {
    cx.read(|cx| {
        let dropdown = window.read(cx).list_dropdown.as_ref()?;
        Some(
            dropdown
                .list
                .innermost()
                .selected_entry()?
                .name()
                .to_owned(),
        )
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
    assert!(bounds(native_window, "breadcrumb-dropdown-0", cx).is_some());
    assert!(bounds(native_window, "picker-row-1", cx).is_some());
    crate::app::web_view::assert_overlay(native_window, "breadcrumb-dropdown-0", cx);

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
    assert!(bounds(native_window, "breadcrumb-query-0", cx).is_some());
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
    press(&window, native_window, "enter", cx);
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
    let generation = cx.read(|cx| window.read(cx).dropdown_generation);
    press(&window, native_window, "escape", cx);
    window.update(cx, |window, cx| {
        window.apply_breadcrumb_listing(generation, Ok(Vec::new()), cx)
    });
    assert!(cx.read(|cx| window.read(cx).list_dropdown.is_none()));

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

#[gpui::test]
fn right_and_left_open_and_close_nested_levels_and_typing_filters_the_innermost(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = dropdown_fixture(cx);
    click_segment(native_window, "breadcrumb-0", cx);
    assert_eq!(levels(&window, cx).len(), 1);

    // Right opens the selected folder, `src`, beside its row.
    press(&window, native_window, "right", cx);
    assert_eq!(
        levels(&window, cx),
        [
            vec!["src", "invalid.txt", "notes.txt", "README.txt"],
            vec!["util", "lib.txt", "main.txt", "Zed.txt"],
        ]
    );
    let parent = bounds(native_window, "breadcrumb-dropdown-0", cx).unwrap();
    let nested = bounds(native_window, "breadcrumb-dropdown-1", cx).unwrap();
    assert!(nested.left() >= parent.right());
    assert!(bounds(native_window, "breadcrumb-dropdown-0", cx).is_some());

    // Right again opens `util`; Right on a file does nothing.
    press(&window, native_window, "right", cx);
    assert_eq!(levels(&window, cx)[2], ["inner", "deep.txt"]);
    press(&window, native_window, "down right", cx);
    assert_eq!(levels(&window, cx).len(), 3);

    // Typing narrows only the innermost list.
    press(&window, native_window, "d e", cx);
    let all = levels(&window, cx);
    assert_eq!(all[2], ["deep.txt"]);
    assert_eq!(all[1].len(), 4);
    assert_eq!(all[0].len(), 4);

    // Escape clears the query, then closes one level at a time; Left too.
    press(&window, native_window, "escape", cx);
    assert_eq!(levels(&window, cx)[2].len(), 2);
    press(&window, native_window, "escape", cx);
    assert_eq!(levels(&window, cx).len(), 2);
    press(&window, native_window, "left", cx);
    assert_eq!(levels(&window, cx).len(), 1);
    press(&window, native_window, "left", cx);
    assert_eq!(levels(&window, cx).len(), 1, "the outermost list stays");
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Popup);
    press(&window, native_window, "escape", cx);
    assert!(levels(&window, cx).is_empty());
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);
}

/// Click the row `index` of list `level`, from where it was last painted.
fn click_row(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    level: usize,
    index: usize,
    cx: &mut TestAppContext,
) {
    let center = cx.read(|cx| {
        let dropdown = window.read(cx).list_dropdown.as_ref().unwrap();
        dropdown.layout.borrow()[level].rows[index].center()
    });
    VisualTestContext::from_window(native_window, cx).simulate_click(center, Modifiers::default());
    settle(cx);
}

#[gpui::test]
fn clicking_a_folder_opens_a_level_and_a_file_from_a_nested_level_opens_and_closes_all(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = dropdown_fixture(cx);
    let (panes, tabs, _) = layout(&window, cx);
    click_segment(native_window, "breadcrumb-0", cx);
    cx.refresh().unwrap();
    click_row(&window, native_window, 0, 0, cx);
    assert_eq!(levels(&window, cx).len(), 2);
    assert_eq!(levels(&window, cx)[1][0], "util");

    // A folder of the nested list opens a third list.
    cx.refresh().unwrap();
    click_row(&window, native_window, 1, 0, cx);
    assert_eq!(levels(&window, cx).len(), 3);
    assert_eq!(levels(&window, cx)[2], ["inner", "deep.txt"]);

    // A folder of the first list closes the lists after it.
    cx.refresh().unwrap();
    click_row(&window, native_window, 0, 0, cx);
    assert_eq!(levels(&window, cx).len(), 2);

    // A click outside every list dismisses them all.
    VisualTestContext::from_window(native_window, cx)
        .simulate_click(gpui::point(px(700.), px(500.)), Modifiers::default());
    settle(cx);
    assert!(levels(&window, cx).is_empty());

    // A file of a nested list opens in the tab and closes every list.
    click_segment(native_window, "breadcrumb-0", cx);
    press(&window, native_window, "right", cx);
    click_row(&window, native_window, 1, 1, cx);
    assert!(levels(&window, cx).is_empty());
    assert_eq!(active_uri(&window, cx), "mem://product/src/lib.txt");
    assert_eq!(layout(&window, cx), (panes, tabs + 1, true));
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);
}

#[gpui::test]
fn a_long_list_has_a_scrollbar_the_pointer_drags(cx: &mut TestAppContext) {
    let files: Vec<_> = (0..40).map(|n| format!("src/util/{n:02}.txt")).collect();
    let (window, native_window) = dropdown_fixture_with(&files, cx);
    open(&window, native_window, "mem://product/src/util/00.txt", cx);
    click_segment(native_window, "breadcrumb-3", cx);
    cx.refresh().unwrap();
    settle(cx);
    let scroll = cx.read(|cx| {
        let dropdown = window.read(cx).list_dropdown.as_ref().unwrap();
        dropdown.layout.borrow()[0].scroll.clone()
    });
    let (list, end) = (scroll.bounds(), scroll.max_offset().y);
    assert!(end > px(0.));
    assert_eq!(scroll.offset().y, px(0.));

    // Dragging the thumb to the end scrolls to the last row.
    let grab = gpui::point(list.right() - px(5.), list.top() + px(5.));
    let below = gpui::point(grab.x, list.bottom() + px(20.));
    let mut visual = VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    assert_eq!(scroll.offset().y, -end);
    visual.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());

    // The released thumb stays, and the list is still open on its file.
    visual.simulate_mouse_move(grab, None, Modifiers::default());
    assert_eq!(scroll.offset().y, -end);
    assert_eq!(rows(&window, cx).len(), 42);
    assert_eq!(active_uri(&window, cx), "mem://product/src/util/00.txt");

    // A press on the track scrolls there without choosing the row under it.
    VisualTestContext::from_window(native_window, cx).simulate_click(grab, Modifiers::default());
    settle(cx);
    assert_eq!(scroll.offset().y, px(0.));
    assert_eq!(rows(&window, cx).len(), 42);
}

#[gpui::test]
fn a_listing_for_a_closed_level_changes_nothing(cx: &mut TestAppContext) {
    let (window, native_window) = dropdown_fixture(cx);
    click_segment(native_window, "breadcrumb-0", cx);
    press(&window, native_window, "right", cx);
    let generation = cx.read(|cx| window.read(cx).dropdown_generation);
    press(&window, native_window, "left", cx);
    window.update(cx, |window, cx| {
        window.apply_breadcrumb_listing(generation, Ok(Vec::new()), cx)
    });
    assert_eq!(levels(&window, cx).len(), 1);
    assert_eq!(rows(&window, cx).len(), 4);
}

fn jump(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) {
    let execution =
        dispatch_product_command(window, native_window, "workbench.jump-to-breadcrumbs", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
}

fn segment(window: &Entity<KnotWindow>, cx: &TestAppContext) -> usize {
    cx.read(|cx| {
        window
            .read(cx)
            .list_dropdown
            .as_ref()
            .unwrap()
            .breadcrumb_click()
            .unwrap()
            .index
    })
}

#[gpui::test]
fn jumping_opens_the_files_siblings_and_left_and_right_move_along_the_path(
    cx: &mut TestAppContext,
) {
    let (window, native_window) = dropdown_fixture(cx);
    jump(&window, native_window, cx);
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Popup);
    assert_eq!(
        rows(&window, cx),
        ["util", "lib.txt", "main.txt", "Zed.txt"]
    );
    assert_eq!(selected_row(&window, cx).as_deref(), Some("main.txt"));
    // The list sits under the file's segment.
    let file = bounds(native_window, "breadcrumb-2", cx).unwrap();
    let list = bounds(native_window, "breadcrumb-dropdown-0", cx).unwrap();
    assert!(list.top() >= file.bottom() && list.left() <= file.right());

    // Left moves out to `src`, then the root, and stops there.
    press(&window, native_window, "left", cx);
    assert_eq!(segment(&window, cx), 1);
    assert_eq!(selected_row(&window, cx).as_deref(), Some("util"));
    press(&window, native_window, "left", cx);
    assert_eq!(segment(&window, cx), 0);
    assert_eq!(
        rows(&window, cx),
        ["src", "invalid.txt", "notes.txt", "README.txt"]
    );
    press(&window, native_window, "left", cx);
    assert_eq!(segment(&window, cx), 0);

    // Right on a folder opens it; on a file it moves to the next segment,
    // which stops at the file's own.
    press(&window, native_window, "right", cx);
    assert_eq!(levels(&window, cx).len(), 2);
    press(&window, native_window, "left down right", cx);
    assert_eq!(segment(&window, cx), 1);
    assert_eq!(levels(&window, cx).len(), 1);
    press(&window, native_window, "down down right right", cx);
    assert_eq!(segment(&window, cx), 2);

    // Escape closes the dropdown and returns focus to the text.
    press(&window, native_window, "escape", cx);
    assert!(levels(&window, cx).is_empty());
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);
}

#[gpui::test]
fn jumping_works_with_the_strip_hidden(cx: &mut TestAppContext) {
    let (window, native_window) = dropdown_fixture(cx);
    let execution =
        dispatch_product_command(&window, native_window, "workbench.toggle-breadcrumbs", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
    assert!(bounds(native_window, "breadcrumbs", cx).is_none());

    jump(&window, native_window, cx);
    assert_eq!(selected_row(&window, cx).as_deref(), Some("main.txt"));
    let editor = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        workbench
            .focused_editor()
            .unwrap()
            .read(cx)
            .interaction_bounds()
            .origin
    });
    let list = bounds(native_window, "breadcrumb-dropdown-0", cx).unwrap();
    assert!(list.top() >= editor.y);

    // Opening a file closes the dropdown and shows the file.
    press(&window, native_window, "up enter", cx);
    assert!(levels(&window, cx).is_empty());
    assert_eq!(active_uri(&window, cx), "mem://product/src/lib.txt");
}

#[gpui::test]
fn jumping_with_no_file_editor_does_nothing(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (filesystems, _) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let (window, native_window) = empty_product_window(&documents, cx);
    settle(cx);
    let execution =
        dispatch_product_command(&window, native_window, "workbench.jump-to-breadcrumbs", cx);
    assert_ne!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert!(levels(&window, cx).is_empty());
}

const CODE: &str = "fn outer() {\n    fn inner() {}\n}\nfn other() {}\n";

/// The fixture with `src/code.rs` open, its syntax giving function symbols,
/// and its caret at `caret`.
fn symbol_fixture(
    caret: usize,
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    provider
        .seed_file(
            ResourceUri::parse("mem://product/src/code.rs").unwrap(),
            CODE.as_bytes(),
        )
        .unwrap();
    cx.set_global(ApplicationFileSystems(filesystems));
    let (window, native_window) = empty_product_window(&documents, cx);
    window.update(cx, |window, cx| {
        window.install_workspace(ResourceUri::parse("mem://product/").unwrap(), cx);
        window.ensure_test_tool(true, cx);
    });
    settle(cx);
    open(&window, native_window, "mem://product/src/code.rs", cx);
    cx.update_window(native_window, |_, window, _| window.activate_window())
        .unwrap();
    let language = Arc::new(
        knot_model::syntax::SyntaxLanguage::new("rust", "", "")
            .unwrap()
            .with_symbols("(function_item name: (identifier) @name) @definition.function")
            .unwrap(),
    );
    let editor = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench.editor(tab).unwrap().clone()
    });
    cx.update(|cx| {
        let model = editor.read(cx).model().clone();
        model.update(cx, |model, cx| {
            model.set_syntax(
                Some(knot_model::syntax::SyntaxState::new(
                    language,
                    Arc::new(|_| None),
                )),
                cx,
            );
        });
        editor.update(cx, |view, cx| {
            view.editor().update(cx, |editor, cx| {
                editor.set_selection(caret, caret, knot_model::editor::Reveal::Nearest, cx)
            })
        });
    });
    // The strip reads symbols after a short delay.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    settle(cx);
    (window, native_window)
}

#[gpui::test]
fn the_strip_follows_the_symbols_around_the_caret(cx: &mut TestAppContext) {
    // Inside `inner`: the root, `src`, the file, `outer`, and `inner`.
    let (window, native_window) = symbol_fixture(CODE.find("inner").unwrap(), cx);
    assert!(bounds(native_window, "breadcrumb-4", cx).is_some());
    assert!(bounds(native_window, "breadcrumb-5", cx).is_none());

    // Between the functions only the file's segments remain.
    let editor = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        workbench
            .editor(workbench.focused_pane().unwrap().active_tab())
            .unwrap()
            .clone()
    });
    let caret = CODE.find("other").unwrap();
    cx.update(|cx| {
        editor.update(cx, |view, cx| {
            view.editor().update(cx, |editor, cx| {
                editor.set_selection(caret, caret, knot_model::editor::Reveal::Nearest, cx)
            })
        })
    });
    assert!(bounds(native_window, "breadcrumb-3", cx).is_some());
    assert!(bounds(native_window, "breadcrumb-4", cx).is_none());
}

#[gpui::test]
fn a_symbol_segments_dropdown_lists_siblings_nests_children_and_jumps(cx: &mut TestAppContext) {
    let (window, native_window) = symbol_fixture(CODE.find("inner").unwrap(), cx);
    click_segment(native_window, "breadcrumb-3", cx);
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Popup);
    assert_eq!(rows(&window, cx), ["outer", "other"]);
    assert_eq!(selected_row(&window, cx).as_deref(), Some("outer"));

    // Right opens the children of the selected symbol.
    press(&window, native_window, "right", cx);
    assert_eq!(levels(&window, cx), [vec!["outer", "other"], vec!["inner"]]);
    press(&window, native_window, "left", cx);

    // Enter jumps to the symbol's name and returns focus to the text.
    press(&window, native_window, "down", cx);
    press(&window, native_window, "enter", cx);
    assert!(levels(&window, cx).is_empty());
    assert_eq!(focus(&window, cx), crate::app::product::Focus::Workbench);
    let caret = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench
            .editor(tab)
            .unwrap()
            .read(cx)
            .editor()
            .read(cx)
            .selection(cx)
            .1
    });
    assert_eq!(caret, CODE.find("other").unwrap());
}

#[gpui::test]
fn right_from_the_file_segment_reaches_the_symbol_segments(cx: &mut TestAppContext) {
    let (window, native_window) = symbol_fixture(CODE.find("inner").unwrap(), cx);
    jump(&window, native_window, cx);
    assert_eq!(segment(&window, cx), 2);
    press(&window, native_window, "right", cx);
    assert_eq!(segment(&window, cx), 3);
    assert_eq!(rows(&window, cx), ["outer", "other"]);
    // Right on a symbol with children opens them; on one without, it moves on.
    press(&window, native_window, "down", cx);
    press(&window, native_window, "right", cx);
    assert_eq!(segment(&window, cx), 4);
    assert_eq!(rows(&window, cx), ["inner"]);
    // The last segment has nothing further.
    press(&window, native_window, "right", cx);
    assert_eq!(segment(&window, cx), 4);
}
