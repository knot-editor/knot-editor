//! The tab context menu: items from the menu registry run against the clicked
//! tab, whichever tab has focus.
use super::*;
use crate::app::documents::DocumentId;
use crate::app::menus::{ApplicationMenus, MenuItem, MenuLocation};
use crate::app::product::Focus;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

fn owner() -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(991), ExtensionLifecycleId::new(1))
}

fn add(command: &str, group: &str, view: Option<&str>, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<ApplicationMenus>()
            .0
            .add(
                owner(),
                MenuLocation::Tab,
                MenuItem {
                    command: command.into(),
                    arguments: CommandArgumentValue::Null,
                    group: Some(group.into()),
                    order: 0,
                    view: view.map(Into::into),
                    context: None,
                    when: Default::default(),
                    multiple: false,
                },
            )
            .unwrap();
    });
}

/// A window of four untitled documents in one pane, the last active, where
/// the third is dirty.
fn fixture(
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, gpui::AnyWindowHandle, [DocumentId; 4]) {
    let documents = install_globals(cx);
    let created = ["a", "b", "c", "d"].map(|text| {
        let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
        let document = documents.update(cx, |documents, cx| {
            documents.create_untitled(text, model.clone(), cx)
        });
        (document, model)
    });
    created[2]
        .1
        .update(cx, |model, _| model.replace(0..0, "unsaved ").unwrap());
    let (window, native_window) = product_window(created[0].0, created[0].1.clone(), cx);
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, cx| {
            let pane = workbench.focused_pane_id().unwrap();
            for (document, model) in &created[1..] {
                workbench
                    .open_tab_for_document(pane, *document, model.clone(), cx)
                    .unwrap();
            }
        });
    });
    cx.update_window(native_window, |_, native_window, _| {
        native_window.activate_window()
    })
    .unwrap();
    settle(cx);
    (window, native_window, created.map(|(document, _)| document))
}

fn tab_documents(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<DocumentId> {
    cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_pane()
            .unwrap()
            .tabs()
            .iter()
            .filter_map(|tab| tab.document_id())
            .collect()
    })
}

fn active_document(window: &Entity<KnotWindow>, cx: &TestAppContext) -> DocumentId {
    cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_pane()
            .unwrap()
            .active_tab()
            .document_id()
            .unwrap()
    })
}

fn right_click_tab(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    index: usize,
    cx: &mut TestAppContext,
) {
    let tab = cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_pane()
            .unwrap()
            .tabs()[index]
            .id()
    });
    cx.refresh().unwrap();
    let selector: &'static str = Box::leak(format!("tab-{}", tab.value()).into_boxed_str());
    let center = VisualTestContext::from_window(native_window, cx)
        .debug_bounds(selector)
        .expect("the tab is laid out")
        .center();
    let mut window_cx = VisualTestContext::from_window(native_window, cx);
    window_cx.simulate_mouse_down(center, MouseButton::Right, Modifiers::default());
    window_cx.simulate_mouse_up(center, MouseButton::Right, Modifiers::default());
    settle(cx);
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

#[gpui::test]
fn a_menu_item_acts_on_the_clicked_tab_and_leaves_focus_and_the_active_tab(
    cx: &mut TestAppContext,
) {
    let (window, native_window, [_, b, _, d]) = fixture(cx);
    add("workbench.toggle-pin-tab", "1_pin", None, cx);
    right_click_tab(&window, native_window, 1, cx);
    assert!(
        cx.read(|cx| window.read(cx).focus == Focus::Popup),
        "an open menu has the popup focus layer"
    );
    crate::app::web_view::assert_overlay(native_window, "popup-menu", cx);
    press(&window, native_window, "down enter", cx);

    // The clicked tab is pinned, which moves it first; the active tab and
    // the focus stay.
    assert_eq!(tab_documents(&window, cx)[0], b);
    assert_eq!(active_document(&window, cx), d);
    cx.read(|cx| {
        assert_eq!(window.read(cx).focus, Focus::Workbench);
        let workbench = window.read(cx).workbench.read(cx);
        assert!(workbench.focused_pane().unwrap().tabs()[0].is_pinned());
    });
}

#[gpui::test]
fn items_show_only_on_the_surfaces_they_are_scoped_to(cx: &mut TestAppContext) {
    let (window, native_window, _) = fixture(cx);
    add("workbench.toggle-pin-tab", "1_pin", None, cx);
    add("workbench.close-tab", "2_close", Some("editor"), cx);
    add("workbench.close-pane", "3_pane", Some("terminal"), cx);
    let directory = tempfile::tempdir().unwrap();
    window.update(cx, |window, cx| {
        let (id, view) = window.create_terminal_in(Some(directory.path().to_owned()), cx);
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench.focused_pane_id().unwrap();
            workbench.open_terminal_tab(pane, id, view);
        });
    });
    settle(cx);
    let commands = |index: usize, cx: &mut TestAppContext| {
        cx.update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                let (pane, tab) = {
                    let pane = window.workbench.read(cx).focused_pane().unwrap();
                    (pane.id(), pane.tabs()[index].id())
                };
                let target = window.capture_tab_target(pane, tab, cx).unwrap();
                window
                    .menu_groups(MenuLocation::Tab, &target, cx)
                    .into_iter()
                    .map(|group| {
                        group
                            .into_iter()
                            .map(|entry| entry.command)
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
        })
        .unwrap()
    };
    assert_eq!(
        commands(0, cx),
        [["workbench.toggle-pin-tab"], ["workbench.close-tab"]]
    );
    assert_eq!(
        commands(4, cx),
        [["workbench.toggle-pin-tab"], ["workbench.close-pane"]]
    );
}

#[gpui::test]
fn closing_the_tabs_to_the_right_prompts_for_the_dirty_ones(cx: &mut TestAppContext) {
    let (window, native_window, [a, b, _, _]) = fixture(cx);
    add("workbench.close-tabs-to-right", "1_close", None, cx);
    right_click_tab(&window, native_window, 1, cx);
    press(&window, native_window, "down enter", cx);
    crate::test_support::wait_until(cx, |cx| cx.has_pending_prompt());

    // Cancelling leaves every tab; answering closes the two to the right.
    cx.simulate_prompt_answer("Cancel");
    settle(cx);
    assert_eq!(tab_documents(&window, cx).len(), 4);
    right_click_tab(&window, native_window, 1, cx);
    press(&window, native_window, "down enter", cx);
    crate::test_support::wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Don't Save");
    crate::test_support::wait_until_eq(cx, |cx| tab_documents(&window, cx).len(), 2);
    assert_eq!(tab_documents(&window, cx), [a, b]);
}

fn add_content(command: &str, view: &str, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<ApplicationMenus>()
            .0
            .add(
                owner(),
                MenuLocation::Content,
                MenuItem {
                    command: command.into(),
                    arguments: CommandArgumentValue::Null,
                    group: Some("1_clipboard".into()),
                    order: 0,
                    view: Some(view.into()),
                    context: None,
                    when: Default::default(),
                    multiple: false,
                },
            )
            .unwrap();
    });
}

/// Right-click the middle of the focused pane's terminal and whether a menu
/// opened.
fn right_click_terminal(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> bool {
    let pane = cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_pane_id()
            .unwrap()
    });
    cx.refresh().unwrap();
    let selector: &'static str = Box::leak(format!("pane-{}", pane.value()).into_boxed_str());
    let mut window_cx = VisualTestContext::from_window(native_window, cx);
    let center = window_cx
        .debug_bounds(selector)
        .expect("the pane is laid out")
        .center();
    window_cx.simulate_mouse_down(center, MouseButton::Right, Modifiers::default());
    window_cx.simulate_mouse_up(center, MouseButton::Right, Modifiers::default());
    settle(cx);
    cx.read(|cx| window.read(cx).focus == Focus::Popup)
}

#[gpui::test]
fn a_terminal_menu_opens_unless_the_program_owns_the_mouse(cx: &mut TestAppContext) {
    let (window, native_window, _) = fixture(cx);
    add_content("copy", "terminal", cx);
    let directory = tempfile::tempdir().unwrap();
    let view = window.update(cx, |window, cx| {
        let (id, view) = window.create_terminal_in(Some(directory.path().to_owned()), cx);
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench.focused_pane_id().unwrap();
            workbench.open_terminal_tab(pane, id, view.clone());
        });
        view
    });
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| view.read(cx).session().read(cx).terminal().is_some())
    });

    assert!(right_click_terminal(&window, native_window, cx));
    press(&window, native_window, "escape", cx);
    assert_eq!(cx.read(|cx| window.read(cx).focus), Focus::Workbench);

    // Mouse tracking hands the click to the program.
    cx.read(|cx| {
        let session = view.read(cx).session().read(cx);
        crate::app::terminal::session::lock(session.terminal().unwrap()).write(b"\x1b[?1000h");
    });
    settle(cx);
    assert!(!right_click_terminal(&window, native_window, cx));
}

#[gpui::test]
fn a_command_with_a_false_condition_is_unavailable_in_a_menu_surface(cx: &mut TestAppContext) {
    let (window, native_window, _) = fixture(cx);
    let unavailable = |cx: &mut TestAppContext| {
        cx.update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                let (pane, tab) = {
                    let pane = window.workbench.read(cx).focused_pane().unwrap();
                    (pane.id(), pane.tabs()[0].id())
                };
                let target = window.capture_tab_target(pane, tab, cx).unwrap();
                let scope = window.context_scope(&target, cx);
                KnotWindow::unavailable_commands(&scope, cx)
            })
        })
        .unwrap()
    };
    assert!(unavailable(cx).contains("workspace.remove-folder"));
    window.update(cx, |window, cx| {
        window.set_window_key(None, "workspace.multiRoot", true, cx)
    });
    assert!(!unavailable(cx).contains("workspace.remove-folder"));
}

#[gpui::test]
fn a_menu_row_shows_the_commands_icon_and_key_caps(cx: &mut TestAppContext) {
    let (window, native_window, _) = fixture(cx);
    add("workbench.close-tab", "1_close", None, cx);
    add("workbench.close-tabs-to-right", "2_pin", None, cx);
    cx.update(|cx| {
        use crate::app::commands::keymaps::ApplicationKeymaps;
        use knot_model::commands::keymaps::BindingOwner;
        crate::app::commands::keymaps::install(cx);
        cx.global_mut::<ApplicationKeymaps>()
            .0
            .set(
                BindingOwner::Extension(ExtensionKey::new(
                    ExtensionId::new(0),
                    ExtensionLifecycleId::new(1),
                )),
                "cmd-w",
                None,
                Some(Command {
                    name: "workbench.close-tab".into(),
                    arguments: CommandArgumentValue::Null,
                }),
            )
            .unwrap();
    });
    right_click_tab(&window, native_window, 1, cx);
    let mut visual = VisualTestContext::from_window(native_window, cx);
    // Tab and content menus draw no icons, whatever their commands have.
    assert!(visual.debug_bounds("menu-icon-Close Tab").is_none());
    assert!(visual.debug_bounds("menu-keycap-Close Tab-0").is_some());
    // A command without a binding shows no key cap.
    assert!(
        visual
            .debug_bounds("menu-keycap-Close Tabs to the Right-0")
            .is_none()
    );
}
