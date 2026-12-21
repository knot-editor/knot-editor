//! Product surfaces driven through a window without a native window: keys go
//! through its router, unclaimed keys to the surface with Knot-side focus,
//! and text to that surface's input.
use super::*;
use crate::app::transient::{InputSpec, TransientOutcome, TransientOwner};
use knot_protocol::{ExtensionId, ExtensionLifecycleId, PickerItem};

fn headless_window(
    documents: &Entity<DocumentCollection>,
    cx: &mut TestAppContext,
) -> (Entity<KnotWindow>, Entity<Buffer>) {
    cx.update(super::super::bind_product_keys);
    let document = cx.update(|cx| create_untitled_document(documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = cx.update(|cx| {
        let workbench = cx.new(|cx| Workbench::new_for_document(document, model.clone(), cx));
        cx.new(|cx| KnotWindow::new(workbench, cx))
    });
    (window, model)
}

fn owner() -> TransientOwner {
    TransientOwner {
        extension: ExtensionId::new(1),
        lifecycle: ExtensionLifecycleId::new(1),
        invocation: None,
        root: None,
    }
}

#[gpui::test]
fn editor_keys_route_and_unclaimed_keys_type(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, model) = headless_window(&documents, cx);
    press_keys(&window, "x y z backspace left", cx);
    type_text(&window, "é", cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "xéy"));
}

#[gpui::test]
fn the_palette_filters_and_runs_a_command(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, model) = headless_window(&documents, cx);
    window.update(cx, |window, cx| window.open_command_palette(cx));
    type_text(&window, "split rightx", cx);
    press_keys(&window, "backspace enter", cx);
    cx.read(|cx| {
        let window = window.read(cx);
        assert!(window.command_palette.is_none());
        assert_eq!(window.focus, super::super::Focus::Workbench);
        assert_eq!(window.workbench.read(cx).panes().len(), 2);
    });
    // Focus is back in an editor, so typing edits the document.
    press_keys(&window, "a", cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "a"));
}

#[gpui::test]
fn a_transient_picker_and_input_settle_from_keys(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, model) = headless_window(&documents, cx);
    let items = ["one", "two", "three"]
        .map(|label| PickerItem {
            tabs: Vec::new(),
            section: None,
            badge: None,
            actions: Vec::new(),
            opens: false,
            disabled: false,
            id: label.to_uppercase(),
            label: label.into(),
            description: None,
            detail: None,
            hint: None,
            icon: None,
            selected: false,
        })
        .to_vec();
    let pick = |items: Vec<PickerItem>, cx: &mut TestAppContext| {
        window
            .update(cx, |window, cx| {
                window.begin_picker(owner(), "Pick".into(), items, None, cx)
            })
            .unwrap()
    };

    let mut picked = pick(items.clone(), cx);
    press_keys(&window, "down down up enter", cx);
    assert_eq!(
        picked.try_recv(),
        Ok(TransientOutcome::Picker("TWO".into(), vec![]))
    );
    let mut picked = pick(items, cx);
    type_text(&window, "thr", cx);
    press_keys(&window, "enter", cx);
    assert_eq!(
        picked.try_recv(),
        Ok(TransientOutcome::Picker("THREE".into(), vec![]))
    );

    let (mut input, _) = window
        .update(cx, |window, cx| {
            window.begin_input(owner(), InputSpec::new("Name", "ab"), None, cx)
        })
        .unwrap();
    press_keys(&window, "backspace", cx);
    type_text(&window, "c", cx);
    press_keys(&window, "left x", cx);
    press_keys(&window, "enter", cx);
    assert_eq!(
        input.try_recv(),
        Ok(TransientOutcome::Input("axc".into(), None))
    );

    let (mut input, _) = window
        .update(cx, |window, cx| {
            window.begin_input(owner(), InputSpec::new("Name", ""), None, cx)
        })
        .unwrap();
    press_keys(&window, "escape", cx);
    assert_eq!(input.try_recv(), Ok(TransientOutcome::Dismissed));
    // A prompt stays outside the value; Backspace deletes text, then
    // dismisses on an empty field.
    let (mut input, _) = window
        .update(cx, |window, cx| {
            window.begin_input(owner(), InputSpec::new("Ex", "a").prompt(":"), None, cx)
        })
        .unwrap();
    press_keys(&window, "backspace", cx);
    assert_eq!(
        input.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    type_text(&window, "b", cx);
    press_keys(&window, "enter", cx);
    assert_eq!(
        input.try_recv(),
        Ok(TransientOutcome::Input("b".into(), None))
    );
    let (mut input, _) = window
        .update(cx, |window, cx| {
            window.begin_input(owner(), InputSpec::new("Ex", "").prompt(":"), None, cx)
        })
        .unwrap();
    press_keys(&window, "backspace", cx);
    assert_eq!(input.try_recv(), Ok(TransientOutcome::Dismissed));
    // An input without a prompt keeps Backspace as a plain edit.
    let (mut input, _) = window
        .update(cx, |window, cx| {
            window.begin_input(owner(), InputSpec::new("Name", ""), None, cx)
        })
        .unwrap();
    press_keys(&window, "backspace", cx);
    assert_eq!(
        input.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    press_keys(&window, "escape", cx);
    // None of those keys reached the editor behind the interactions.
    press_keys(&window, "q", cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "q"));
}

#[cfg(unix)]
#[gpui::test]
fn terminal_keys_and_text_reach_the_program(cx: &mut TestAppContext) {
    use crate::app::terminal::{session::TerminalSession, view::TerminalView};

    let documents = install_globals(cx);
    let (window, _) = headless_window(&documents, cx);
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("keys.hex");
    let expected = "hi\x1b[Aé\r".as_bytes();
    let script = format!(
        "stty raw -echo; printf ready; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
        expected.len(),
        destination.display()
    );
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            knot_terminal::PtyOptions {
                shell: Some(knot_terminal::Shell::new(
                    "/bin/sh",
                    vec!["-c".into(), script],
                )),
                ..Default::default()
            },
            cx,
        )
    });
    let ready = |session: &TerminalSession| {
        session
            .with_terminal(|terminal| terminal.text().contains("ready"))
            .unwrap_or(false)
    };
    wait_for_api_condition(cx, |cx| ready(session.read(cx)));
    cx.update(|cx| {
        let id = cx
            .global::<ApplicationTerminalSessions>()
            .0
            .borrow_mut()
            .allocate_id();
        cx.global::<ApplicationTerminalSessions>()
            .0
            .borrow_mut()
            .sessions
            .insert(id, session.clone());
        let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
        window.update(cx, |window, cx| {
            let pane = window.workbench.read(cx).focused_pane_id().unwrap();
            let tab = window.workbench.update(cx, |workbench, _| {
                workbench.open_terminal_tab(pane, id, view).unwrap()
            });
            window.activate_tab(pane, tab, cx);
        });
    });
    press_keys(&window, "h i up", cx);
    type_text(&window, "é", cx);
    press_keys(&window, "enter", cx);
    wait_for_api_condition(cx, |cx| {
        matches!(
            session.read(cx).status(),
            crate::app::terminal::session::TerminalStatus::Exited(_)
        )
    });
    let bytes: Vec<u8> = std::fs::read_to_string(destination)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(bytes, expected);
}
