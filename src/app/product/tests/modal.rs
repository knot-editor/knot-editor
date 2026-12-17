use super::*;
use crate::app::documents::DocumentId;
use crate::app::product::Focus;
use crate::app::product::modal::{ModalRejection, ModalSpec};
use crate::app::view_controls::ControlItem;
use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec};
use crate::app::workbench::CommandView;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

/// A window over an untitled document, with keys bound as Knot binds them.
fn window(
    cx: &mut TestAppContext,
) -> (
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
    Entity<DocumentCollection>,
    DocumentId,
) {
    let documents = install_globals(cx);
    cx.update(crate::app::commands::keymaps::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    (window, native_window, documents, document)
}

fn run(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) -> CommandOutcome {
    let execution = dispatch_product_command(window, native_window, name, cx);
    let outcome = wait_for_command(execution, cx);
    settle(cx);
    outcome
}

fn modal_open(window: &Entity<KnotWindow>, cx: &TestAppContext) -> bool {
    cx.read(|cx| window.read(cx).modal_view().is_some())
}

fn focus(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Focus {
    cx.read(|cx| window.read(cx).focus)
}

/// The label of the focused button, or `editor` for an editor.
fn focused(window: &Entity<KnotWindow>, cx: &TestAppContext) -> String {
    cx.read(
        |cx| match window.read(cx).focused_command_view(cx).unwrap() {
            CommandView::Controls(view) => {
                let view = view.read(cx);
                view.buttons()[view.selected()].0.clone()
            }
            CommandView::Editor(_) => "editor".to_owned(),
            _ => "other".to_owned(),
        },
    )
}

fn member(focused: bool, content: ContentSpec) -> MemberSpec {
    MemberSpec {
        key: None,
        size: LayoutSize::Auto,
        focused,
        title: None,
        limit: None,
        resize: None,
        content,
    }
}

/// A form: a framed editor over `buffer`, focused, over an OK button.
fn form(buffer: &Entity<Buffer>, dismissable: bool) -> ModalSpec {
    ModalSpec {
        id: "form".to_owned(),
        title: "Form".to_owned(),
        toolbar: Vec::new(),
        layout: GroupSpec {
            arrangement: Arrangement::Column,
            max_width: None,
            continuous: false,
            dividers: false,
            members: vec![
                member(
                    true,
                    ContentSpec::Editor {
                        buffer: buffer.clone(),
                        document: None,
                        placeholder: None,
                        view: None,
                        frame: true,
                        follow: false,
                    },
                ),
                member(
                    false,
                    ContentSpec::Controls {
                        items: vec![ControlItem::Button {
                            label: "OK".to_owned(),
                            icon: None,
                            primary: true,
                            disabled: false,
                            command: super::super::commands::CLOSE_MODAL_COMMAND.to_owned(),
                            arguments: CommandArgumentValue::Null,
                            focused: false,
                        }],
                        align: Default::default(),
                    },
                ),
            ],
        },
        width: None,
        height: None,
        dismissable,
    }
}

fn button(label: &str) -> ControlItem {
    ControlItem::Button {
        label: label.to_owned(),
        icon: None,
        primary: false,
        disabled: false,
        command: super::super::commands::CLOSE_MODAL_COMMAND.to_owned(),
        arguments: CommandArgumentValue::Null,
        focused: false,
    }
}

fn label(text: &str) -> ControlItem {
    ControlItem::Label {
        text: crate::app::view_controls::LabelText::Plain(text.to_owned()),
        size: None,
        color: None,
        font_weight: None,
        font_style: None,
        underline: false,
        selectable: false,
    }
}

/// Three rows of labels over Cancel and OK, which both close it.
fn open_dialog(window: &Entity<KnotWindow>, cx: &mut TestAppContext) {
    let row = |items| {
        member(
            false,
            ContentSpec::Controls {
                items,
                align: Default::default(),
            },
        )
    };
    let spec = ModalSpec {
        id: "dialog".to_owned(),
        title: "Dialog".to_owned(),
        toolbar: Vec::new(),
        layout: GroupSpec {
            arrangement: Arrangement::Column,
            max_width: None,
            continuous: false,
            dividers: false,
            members: vec![
                row(vec![label("One")]),
                row(vec![label("Two")]),
                row(vec![label("Three")]),
                row(vec![button("Cancel"), button("OK")]),
            ],
        },
        width: Some(360.),
        height: None,
        dismissable: true,
    };
    window
        .update(cx, |window, cx| window.open_modal(spec, cx))
        .unwrap();
    settle(cx);
}

fn open_form(
    window: &Entity<KnotWindow>,
    dismissable: bool,
    cx: &mut TestAppContext,
) -> Entity<Buffer> {
    let buffer = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    let spec = form(&buffer, dismissable);
    window
        .update(cx, |window, cx| window.open_modal(spec, cx))
        .unwrap();
    settle(cx);
    buffer
}

#[gpui::test]
fn a_modal_s_buttons_tab_and_escape_closes_it(cx: &mut TestAppContext) {
    let (window, _, _, _) = window(cx);
    open_dialog(&window, cx);
    assert!(modal_open(&window, cx));
    assert_eq!(focus(&window, cx), Focus::Modal);
    cx.read(|cx| {
        let view = window.read(cx).modal_view().unwrap().read(cx);
        assert_eq!(view.control_labels(cx), ["One", "Two", "Three"]);
    });
    assert_eq!(focused(&window, cx), "Cancel");

    press_keys(&window, "tab", cx);
    assert_eq!(focused(&window, cx), "OK");
    press_keys(&window, "tab", cx);
    assert_eq!(focused(&window, cx), "Cancel");
    press_keys(&window, "shift-tab", cx);
    assert_eq!(focused(&window, cx), "OK");

    // A window shows one modal.
    let buffer = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    let second = window.update(cx, |window, cx| window.open_modal(form(&buffer, true), cx));
    assert_eq!(second, Err(ModalRejection::Open));

    press_keys(&window, "escape", cx);
    assert!(!modal_open(&window, cx));
    assert_eq!(focus(&window, cx), Focus::Workbench);
}

#[gpui::test]
fn a_modal_without_a_height_takes_its_rows_of_controls_height(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window(cx);
    open_dialog(&window, cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let panel = visual.debug_bounds("modal").unwrap();
    let header = crate::app::design_system::toolbar::HEIGHT;
    // The header, three labels, and the buttons.
    assert!(
        f32::from(panel.size.height) > 3. * header,
        "{:?}",
        panel.size
    );
}

#[gpui::test]
fn the_close_button_runs_modal_close_which_needs_a_modal(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window(cx);
    let close = super::super::commands::CLOSE_MODAL_COMMAND;
    assert_eq!(
        run(&window, native_window, close, cx),
        CommandOutcome::Unavailable
    );
    open_dialog(&window, cx);
    press_keys(&window, "tab enter", cx);
    settle(cx);
    assert!(!modal_open(&window, cx));
    assert_eq!(focus(&window, cx), Focus::Workbench);
}

#[gpui::test]
fn the_workbench_behind_a_modal_takes_no_keys_or_bindings_but_quit_runs(cx: &mut TestAppContext) {
    let (window, _, documents, document) = window(cx);
    install_failing_recovery(cx);
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| model.replace(0..0, "dirty").unwrap());
    window.update(cx, |window, cx| window.focus_active_surface(cx));
    cx.read(|cx| {
        assert_eq!(
            keymap_command(cx, "secondary-w", None).as_deref(),
            Some(CLOSE_TAB_COMMAND)
        );
    });
    open_dialog(&window, cx);

    type_text(&window, "x", cx);
    press_keys(&window, "secondary-w", cx);
    cx.read(|cx| {
        assert_eq!(model.read(cx).text(), "dirty");
        assert_eq!(window.read(cx).workbench.read(cx).tab_snapshots().len(), 1);
    });
    assert!(modal_open(&window, cx));

    // Quit asks about the dirty document, behind the modal.
    press_keys(&window, "secondary-q", cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    settle(cx);
    assert!(modal_open(&window, cx));
}

#[gpui::test]
fn the_edit_keys_reach_the_modal_s_editor_and_not_the_workbench(cx: &mut TestAppContext) {
    let (window, _, documents, document) = window(cx);
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let buffer = open_form(&window, true, cx);
    type_text(&window, "typed", cx);
    press_keys(&window, "secondary-a secondary-c", cx);
    settle(cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text())),
        Some("typed".to_owned())
    );
    press_keys(&window, "secondary-x", cx);
    settle(cx);
    assert_eq!(cx.read(|cx| buffer.read(cx).text()), "");
    press_keys(&window, "secondary-v secondary-v", cx);
    settle(cx);
    assert_eq!(cx.read(|cx| buffer.read(cx).text()), "typedtyped");
    press_keys(&window, "secondary-z", cx);
    settle(cx);
    assert_eq!(cx.read(|cx| buffer.read(cx).text()), "typed");
    assert_eq!(cx.read(|cx| model.read(cx).text()), "");
    assert!(modal_open(&window, cx));
}

#[gpui::test]
fn escape_reaches_a_binding_in_the_modal_context_before_it_closes_the_modal(
    cx: &mut TestAppContext,
) {
    const SOURCE: &str = r#"
        import { commands, keymaps } from "knot";
        await commands.register("form.escape", ({ editor }) => editor.setKeyContext("escaped", true));
        keymaps.bind("escape", "form.escape", { view: "editor", context: "modal:form" });
    "#;
    let (window, _, _, _) = window(cx);
    let key = ExtensionKey::new(ExtensionId::new(741), ExtensionLifecycleId::new(1));
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<crate::app::commands::keymaps::ApplicationKeymaps>()
            .0
            .listing()
            .iter()
            .any(|binding| binding.context.as_deref() == Some("modal:form"))
    });
    let buffer = open_form(&window, true, cx);
    assert_eq!(focused(&window, cx), "editor");
    let target = window.update(cx, |window, cx| window.capture_command_target(cx));
    let editor = cx.read(|cx| match target.command_view(cx) {
        Some(CommandView::Editor(view)) => {
            assert_eq!(view.read(cx).model(), &buffer);
            view.read(cx).editor().clone()
        }
        _ => panic!("the modal's editor is not the target"),
    });

    type_text(&window, "typed", cx);
    assert_eq!(cx.read(|cx| buffer.read(cx).text()), "typed");
    press_keys(&window, "escape", cx);
    wait_for_api_condition(cx, |cx| editor.read(cx).key_contexts() == ["escaped"]);
    assert!(modal_open(&window, cx));

    // On the button no binding claims Escape, so it closes the modal.
    press_keys(&window, "tab", cx);
    assert_eq!(focused(&window, cx), "OK");
    press_keys(&window, "escape", cx);
    assert!(!modal_open(&window, cx));
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
}

#[gpui::test]
fn escape_leaves_a_modal_that_is_not_dismissable_open(cx: &mut TestAppContext) {
    let (window, _, _, _) = window(cx);
    open_form(&window, false, cx);
    press_keys(&window, "tab escape", cx);
    assert!(modal_open(&window, cx));
    assert_eq!(focus(&window, cx), Focus::Modal);
}

#[gpui::test]
fn a_picker_over_the_modal_returns_focus_to_it(cx: &mut TestAppContext) {
    let (window, _, _, _) = window(cx);
    open_dialog(&window, cx);
    press_keys(&window, "tab", cx);
    let item = knot_protocol::PickerItem {
        tabs: Vec::new(),
        section: None,
        badge: None,
        actions: Vec::new(),
        opens: false,
        disabled: false,
        icon: None,
        selected: false,
        id: "row".into(),
        label: "Row".into(),
        description: None,
        detail: None,
        hint: None,
    };
    window
        .update(cx, |window, cx| {
            window.begin_owned_picker(None, "Pick".into(), vec![item], None, cx)
        })
        .unwrap();
    settle(cx);
    assert_eq!(focus(&window, cx), Focus::Transient);

    press_keys(&window, "escape", cx);
    assert_eq!(focus(&window, cx), Focus::Modal);
    assert!(modal_open(&window, cx));
    assert_eq!(focused(&window, cx), "OK");
}

#[gpui::test]
fn the_window_closes_with_a_modal_open(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window(cx);
    open_form(&window, true, cx);
    let weak = window.downgrade();
    drop(window);
    cx.update_window(native_window, |_, native_window, _| {
        native_window.remove_window()
    })
    .unwrap();
    settle(cx);
    assert!(!cx.read(|cx| cx.windows().contains(&native_window)));
    assert!(weak.upgrade().is_none());
}
