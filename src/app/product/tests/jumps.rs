//! The window's jump history: tab switches record, and Back and Forward step
//! through it, reopening closed files.
use super::*;
use crate::app::editor::Editor;
use crate::test_support::{settle, wait_until};

const FILES: [&str; 3] = ["a.txt", "b.txt", "c.txt"];

fn uri(name: &str) -> ResourceUri {
    ResourceUri::parse(&format!("mem://product/{name}")).unwrap()
}

/// A window over an empty untitled document, with three 30-line files
/// served.
fn jump_window(cx: &mut TestAppContext) -> (Entity<KnotWindow>, gpui::AnyWindowHandle) {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    let text = (0..30)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    for name in FILES {
        provider.seed_file(uri(name), text.as_bytes()).unwrap();
    }
    cx.set_global(ApplicationFileSystems(filesystems));
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    product_window(document, model, cx)
}

/// Open `name`, giving it focus unless `keep_focus`.
fn open(window: &Entity<KnotWindow>, name: &str, keep_focus: bool, cx: &mut TestAppContext) {
    let target = cx.read(|cx| current_open_target(window, cx));
    let mut opened = window.update(cx, |window, cx| {
        window.start_open_operation_with(
            OpenRequest::from_uri_for_product(uri(name)),
            target,
            super::super::operations::OpenOptions {
                keep_focus,
                ..Default::default()
            },
            cx,
        )
    });
    let mut result = None;
    wait_until(cx, |_| {
        result = opened.try_recv().ok();
        result.is_some()
    });
    assert!(result.unwrap().is_ok(), "{name} did not open");
    settle(cx);
}

fn focused_editor(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Entity<Editor> {
    cx.read(|cx| window.read(cx).focused_center_editor(cx).unwrap())
}

/// The focused editor's file name and caret line.
fn position(window: &Entity<KnotWindow>, cx: &TestAppContext) -> (String, usize) {
    let editor = focused_editor(window, cx);
    cx.read(|cx| {
        let model = editor.read(cx).model().clone();
        let documents = cx.global::<ApplicationDocuments>().0.read(cx);
        let document = documents.document_for_model(&model).unwrap();
        let name = documents.get(document).unwrap().resource_uri().unwrap();
        let name = name.to_string().rsplit('/').next().unwrap().to_owned();
        let caret = editor.read(cx).selection(cx).1;
        (name, model.read(cx).line_of_offset(caret))
    })
}

/// Put the focused editor's caret at the start of `line`.
fn go_to(window: &Entity<KnotWindow>, line: usize, cx: &mut TestAppContext) {
    let editor = focused_editor(window, cx);
    editor.update(cx, |editor, cx| {
        editor.go_to_line_column(line + 1, None, cx)
    });
    settle(cx);
}

/// The pane, tab, and document of the tab showing `name`.
fn tab_of(
    window: &Entity<KnotWindow>,
    name: &str,
    cx: &TestAppContext,
) -> (
    super::super::PaneId,
    super::super::TabId,
    super::super::DocumentId,
) {
    cx.read(|cx| {
        let documents = cx.global::<ApplicationDocuments>().0.read(cx);
        let document = documents.document_for_resource(&uri(name)).unwrap();
        let workbench = window.read(cx).workbench.read(cx);
        workbench
            .panes()
            .iter()
            .find_map(|pane| {
                let tab = pane
                    .tabs()
                    .iter()
                    .find(|tab| tab.document_id() == Some(document))?;
                Some((pane.id(), tab.id(), document))
            })
            .unwrap()
    })
}

fn activate(window: &Entity<KnotWindow>, name: &str, cx: &mut TestAppContext) {
    let (pane, tab, _) = tab_of(window, name, cx);
    window.update(cx, |window, cx| window.activate_tab(pane, tab, cx));
    settle(cx);
}

fn close(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    name: &str,
    cx: &mut TestAppContext,
) {
    let (pane, tab, document) = tab_of(window, name, cx);
    cx.update_window(native_window, |_, native, cx| {
        window.update(cx, |window, cx| {
            window.close_tab(pane, tab, document, native, cx)
        })
    })
    .unwrap();
    settle(cx);
}

/// Step back (negative) or forward `count` entries and wait for any reopen.
fn step(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    count: i32,
    cx: &mut TestAppContext,
) -> CommandOutcome {
    let name = if count < 0 {
        "workbench.back"
    } else {
        "workbench.forward"
    };
    let arguments = CommandArgumentValue::Object(
        [(
            "count".to_owned(),
            CommandArgumentValue::Number(f64::from(count.abs())),
        )]
        .into(),
    );
    let execution = dispatch_product_command_with(window, native_window, name, arguments, cx);
    let outcome = wait_for_command(execution, cx);
    settle(cx);
    outcome
}

fn at(name: &str, line: usize) -> (String, usize) {
    (name.to_owned(), line)
}

#[gpui::test]
fn back_and_forward_step_through_tab_switches(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    go_to(&window, 5, cx);
    open(&window, "b.txt", false, cx);
    go_to(&window, 8, cx);
    activate(&window, "a.txt", cx);
    assert_eq!(position(&window, cx), at("a.txt", 5));

    assert_eq!(
        step(&window, native_window, -1, cx),
        CommandOutcome::Completed
    );
    assert_eq!(position(&window, cx), at("b.txt", 8));
    // Nothing is older: the untitled document was empty.
    assert_eq!(
        step(&window, native_window, -1, cx),
        CommandOutcome::Unavailable
    );
    assert_eq!(position(&window, cx), at("b.txt", 8));

    assert_eq!(
        step(&window, native_window, 1, cx),
        CommandOutcome::Completed
    );
    assert_eq!(position(&window, cx), at("a.txt", 5));
    assert_eq!(
        step(&window, native_window, 1, cx),
        CommandOutcome::Unavailable
    );
}

#[gpui::test]
fn an_unfocused_open_records_nothing(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    go_to(&window, 5, cx);
    open(&window, "b.txt", true, cx);
    assert_eq!(position(&window, cx), at("b.txt", 0));
    assert_eq!(
        step(&window, native_window, -1, cx),
        CommandOutcome::Unavailable
    );
}

#[gpui::test]
fn back_reopens_a_closed_file_at_its_position(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    go_to(&window, 5, cx);
    open(&window, "b.txt", false, cx);
    go_to(&window, 8, cx);
    close(&window, native_window, "a.txt", cx);
    assert_eq!(position(&window, cx), at("b.txt", 8));

    assert_eq!(
        step(&window, native_window, -1, cx),
        CommandOutcome::Completed
    );
    wait_until(cx, |cx| {
        cx.read(|cx| {
            cx.global::<ApplicationDocuments>()
                .0
                .read(cx)
                .document_for_resource(&uri("a.txt"))
                .is_some()
        })
    });
    settle(cx);
    assert_eq!(position(&window, cx), at("a.txt", 5));

    // Arriving recorded nothing, so Forward returns where Back started.
    assert_eq!(
        step(&window, native_window, 1, cx),
        CommandOutcome::Completed
    );
    assert_eq!(position(&window, cx), at("b.txt", 8));
}

#[gpui::test]
fn a_count_steps_several_entries(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    for (name, line) in [("a.txt", 3), ("b.txt", 7), ("c.txt", 9)] {
        open(&window, name, false, cx);
        go_to(&window, line, cx);
    }
    assert_eq!(
        step(&window, native_window, -2, cx),
        CommandOutcome::Completed
    );
    assert_eq!(position(&window, cx), at("a.txt", 3));
    assert_eq!(
        step(&window, native_window, 2, cx),
        CommandOutcome::Completed
    );
    assert_eq!(position(&window, cx), at("c.txt", 9));
}

/// Whether Back has an entry; when it does, it is taken.
fn back_returns(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> bool {
    step(window, native_window, -1, cx) == CommandOutcome::Completed
}

#[gpui::test]
fn a_large_caret_move_records_and_a_small_one_does_not(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    go_to(&window, 10, cx);
    assert!(!back_returns(&window, native_window, cx));

    go_to(&window, 25, cx);
    assert_eq!(position(&window, cx), at("a.txt", 25));
    assert!(back_returns(&window, native_window, cx));
    assert_eq!(position(&window, cx), at("a.txt", 10));
}

#[gpui::test]
fn an_edit_moving_the_caret_far_records_nothing(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    let editor = focused_editor(&window, cx);
    editor.update(cx, |editor, cx| {
        editor.type_text(None, &"x\n".repeat(15), cx);
    });
    settle(cx);
    assert!(position(&window, cx).1 >= 15);
    assert!(!back_returns(&window, native_window, cx));
}

#[gpui::test]
fn jump_commands_record_whatever_the_distance(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    go_to(&window, 28, cx);
    let editor = focused_editor(&window, cx);
    editor.update(cx, |editor, cx| {
        editor.execute_editing_command("editor.move-document-end", cx)
    });
    settle(cx);
    assert_ne!(position(&window, cx), at("a.txt", 28));
    assert!(back_returns(&window, native_window, cx));
    assert_eq!(position(&window, cx), at("a.txt", 28));
}

/// Open `name` as a jump to `selection`, giving it focus.
fn open_jumping(
    window: &Entity<KnotWindow>,
    name: &str,
    selection: (u64, u64),
    preview: bool,
    cx: &mut TestAppContext,
) {
    let target = cx.read(|cx| current_open_target(window, cx));
    let mut opened = window.update(cx, |window, cx| {
        window.start_open_operation_with(
            OpenRequest::from_uri_for_product(uri(name)),
            target,
            super::super::operations::OpenOptions {
                selection: Some((selection.0, selection.1, crate::app::editor::Reveal::Center)),
                jump: true,
                preview,
                ..Default::default()
            },
            cx,
        )
    });
    let mut result = None;
    wait_until(cx, |_| {
        result = opened.try_recv().ok();
        result.is_some()
    });
    assert!(result.unwrap().is_ok(), "{name} did not open");
    settle(cx);
}

#[gpui::test]
fn an_open_at_a_position_is_one_jump(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open(&window, "a.txt", false, cx);
    go_to(&window, 5, cx);
    // Lines 0 to 9 take 7 bytes each and later ones 8: line 20 starts at 150.
    open_jumping(&window, "b.txt", (150, 150), false, cx);
    assert_eq!(position(&window, cx), at("b.txt", 20));

    assert!(back_returns(&window, native_window, cx));
    assert_eq!(position(&window, cx), at("a.txt", 5));
    // The file's start was not recorded on the way.
    assert!(!back_returns(&window, native_window, cx));
}

#[gpui::test]
fn a_preview_replaced_by_an_open_at_a_position_keeps_its_place(cx: &mut TestAppContext) {
    let (window, native_window) = jump_window(cx);
    open_jumping(&window, "a.txt", (35, 35), true, cx);
    assert_eq!(position(&window, cx), at("a.txt", 5));
    open_jumping(&window, "b.txt", (150, 150), true, cx);
    assert_eq!(position(&window, cx), at("b.txt", 20));

    assert!(back_returns(&window, native_window, cx));
    assert_eq!(position(&window, cx), at("a.txt", 5));
}
