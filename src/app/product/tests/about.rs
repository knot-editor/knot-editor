use super::*;
use crate::app::build_info;
use crate::app::product::floating::FloatingWindow;
use crate::test_support::settle;

/// A window over an untitled document, with keys bound as Knot binds them.
fn window(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle, Entity<Buffer>) {
    let documents = install_globals(cx);
    cx.update(crate::app::product::bind_product_keys);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model.clone(), cx);
    (window, native_window, model)
}

fn open_about(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> gpui::WindowHandle<FloatingWindow> {
    let execution = dispatch_product_command(
        window,
        native_window,
        super::super::commands::ABOUT_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
    cx.read(super::super::about::about_window).unwrap()
}

fn about_open(cx: &TestAppContext) -> bool {
    cx.read(super::super::about::about_window).is_some()
}

#[gpui::test]
fn about_opens_a_floating_window_outside_the_editor_windows_and_a_second_focuses_it(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _) = window(cx);
    let about = open_about(&window, native_window, cx);
    cx.read(|cx| {
        let view = about.read(cx).unwrap().view().read(cx);
        assert_eq!(
            view.control_labels(cx),
            [
                "Knot".to_owned(),
                format!("Version {}", build_info::VERSION),
                format!("Commit {}", build_info::COMMIT),
            ]
        );
        assert_eq!(cx.active_window(), Some(about.into()));
        // The session and commands know only the editor window.
        assert_eq!(
            crate::app::product::windows(cx),
            std::slice::from_ref(&window)
        );
        assert_eq!(crate::app::product::active_window(cx), None);
    });

    cx.update_window(native_window, |_, window, _| window.activate_window())
        .unwrap();
    assert_eq!(open_about(&window, native_window, cx), about);
    assert_eq!(cx.read(|cx| cx.active_window()), Some(about.into()));
    assert_eq!(cx.windows().len(), 2);
}

#[gpui::test]
fn about_takes_its_content_s_height(cx: &mut TestAppContext) {
    let (window, native_window, _) = window(cx);
    let about = open_about(&window, native_window, cx);
    cx.refresh().unwrap();
    settle(cx);
    let mut visual = gpui::VisualTestContext::from_window(about.into(), cx);
    let content = visual.debug_bounds("floating-content").unwrap();
    let bounds = cx
        .update_window(about.into(), |_, window, _| window.bounds())
        .unwrap();
    assert_eq!(bounds.size, gpui::size(gpui::px(280.), content.size.height));
}

#[gpui::test]
fn close_tab_keys_and_closing_the_window_close_about(cx: &mut TestAppContext) {
    let (window, native_window, _) = window(cx);
    let about = open_about(&window, native_window, cx);
    cx.simulate_keystrokes(about.into(), "secondary-w");
    settle(cx);
    assert!(!about_open(cx));
    // The editor window keeps its tab.
    assert_eq!(
        cx.read(|cx| window.read(cx).workbench.read(cx).tab_snapshots().len()),
        1
    );

    let about = open_about(&window, native_window, cx);
    cx.update_window(about.into(), |_, window, _| window.remove_window())
        .unwrap();
    settle(cx);
    assert!(!about_open(cx));
    assert_ne!(open_about(&window, native_window, cx), about);
}

#[gpui::test]
fn copy_copies_the_text_selected_in_about(cx: &mut TestAppContext) {
    let (window, native_window, _) = window(cx);
    let about = open_about(&window, native_window, cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(about.into(), cx);
    // The last row's label: the commit.
    let commit = visual.debug_bounds("control-0").unwrap().center();
    visual.simulate_mouse_move(commit, None, gpui::Modifiers::default());
    visual.simulate_event(gpui::MouseDownEvent {
        position: commit,
        modifiers: gpui::Modifiers::default(),
        button: gpui::MouseButton::Left,
        click_count: 3,
        first_mouse: false,
    });
    visual.simulate_mouse_up(commit, gpui::MouseButton::Left, gpui::Modifiers::default());
    settle(cx);
    cx.simulate_keystrokes(about.into(), "secondary-c");
    settle(cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some(format!("Commit {}", build_info::COMMIT))
    );
}

#[gpui::test]
fn quit_runs_from_about_and_other_keys_do_not(cx: &mut TestAppContext) {
    let (window, native_window, model) = window(cx);
    install_failing_recovery(cx);
    model.update(cx, |model, _| model.replace(0..0, "dirty").unwrap());
    let about = open_about(&window, native_window, cx);
    cx.simulate_keystrokes(about.into(), "secondary-s x");
    settle(cx);
    assert_eq!(cx.read(|cx| model.read(cx).text()), "dirty");
    assert!(!cx.has_pending_prompt());

    // Quit asks about the dirty document.
    cx.simulate_keystrokes(about.into(), "secondary-q");
    settle(cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    settle(cx);
    assert!(about_open(cx));
}
