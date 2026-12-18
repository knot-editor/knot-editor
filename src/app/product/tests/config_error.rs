use super::*;
use crate::app::personal_config::{ConfigDiagnostic, ConfigPhase};
use crate::app::product::floating::FloatingWindow;
use crate::test_support::settle;

fn diagnostic() -> ConfigDiagnostic {
    ConfigDiagnostic {
        phase: Some(ConfigPhase::PostInit),
        path: std::path::PathBuf::from("config").join("knot/post-init.js"),
        line: Some(7),
        column: Some(3),
        cause: "Error: bad configuration".into(),
        stack: Some("at post-init.js:7:3".into()),
    }
}

fn quits() -> usize {
    crate::app::extensions::host::QUITS.with(std::cell::Cell::get)
}

fn open_error(cx: &mut TestAppContext) -> gpui::WindowHandle<FloatingWindow> {
    install_globals(cx);
    cx.update(crate::app::product::bind_product_keys);
    cx.update(|cx| crate::app::product::config_error::open(diagnostic(), cx));
    settle(cx);
    cx.windows()[0].downcast::<FloatingWindow>().unwrap()
}

#[gpui::test]
fn the_error_is_the_only_window_and_shows_the_diagnostic(cx: &mut TestAppContext) {
    let error = open_error(cx);
    assert_eq!(cx.windows().len(), 1);
    cx.read(|cx| {
        assert!(crate::app::product::windows(cx).is_empty());
        let view = error.read(cx).unwrap().view().read(cx);
        assert_eq!(
            view.control_labels(cx),
            [
                "Personal configuration failed".to_owned(),
                "Post-init".to_owned(),
                format!("{}:7:3", diagnostic().path.display()),
            ]
        );
        assert_eq!(
            view.control_buttons(cx),
            [("Copy".to_owned(), false), ("Quit".to_owned(), false)]
        );
        let leaves = view.leaves();
        let editor = leaves
            .iter()
            .find_map(|leaf| leaf.editor())
            .unwrap()
            .read(cx)
            .editor()
            .read(cx);
        assert_eq!(
            editor.model().read(cx).text(),
            "Error: bad configuration\nat post-init.js:7:3"
        );
    });
}

#[gpui::test]
fn copy_places_the_complete_diagnostic_on_the_clipboard(cx: &mut TestAppContext) {
    let error = open_error(cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(error.into(), cx);
    let copy = visual.debug_bounds("control-0").unwrap().center();
    visual.simulate_click(copy, gpui::Modifiers::default());
    settle(cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some(format!(
            "Knot personal configuration failed during Post-init\n{}:7:3\nError: bad configuration\nat post-init.js:7:3",
            diagnostic().path.display()
        ))
    );
}

#[gpui::test]
fn copy_copies_the_selection_of_the_editor(cx: &mut TestAppContext) {
    let error = open_error(cx);
    cx.simulate_keystrokes(error.into(), "secondary-a secondary-c");
    settle(cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some("Error: bad configuration\nat post-init.js:7:3".to_owned())
    );
}

#[gpui::test]
fn quit_and_closing_the_window_quit(cx: &mut TestAppContext) {
    let error = open_error(cx);
    let before = quits();
    cx.simulate_keystrokes(error.into(), "secondary-q");
    assert_eq!(quits(), before + 1);

    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(error.into(), cx);
    let quit = visual.debug_bounds("control-1").unwrap().center();
    visual.simulate_click(quit, gpui::Modifiers::default());
    settle(cx);
    assert_eq!(quits(), before + 2);

    cx.simulate_keystrokes(error.into(), "secondary-w");
    assert_eq!(quits(), before + 3);
    // The close button asks the window, which quits instead of closing.
    let mut visual = gpui::VisualTestContext::from_window(error.into(), cx);
    assert!(!visual.simulate_close());
    settle(cx);
    assert_eq!(quits(), before + 4);
}
