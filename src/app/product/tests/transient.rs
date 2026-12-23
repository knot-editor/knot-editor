//! Transient extension interactions own one window-local overlay.
use super::operations::{empty_headless_window, empty_product_window};
use super::*;
use crate::app::extensions::host::handlers::TransientError;
use crate::app::product::PickerScope;
use crate::app::transient::{InputSpec, InputView, PromptText, TransientOutcome, TransientOwner};
use knot_protocol::{CommandInvocationId, PickerItem};

fn owner(invocation: Option<u64>) -> TransientOwner {
    TransientOwner {
        extension: ExtensionId::new(7),
        lifecycle: ExtensionLifecycleId::new(3),
        invocation: invocation.map(CommandInvocationId::new),
        root: None,
    }
}

fn picker_items() -> Vec<PickerItem> {
    vec![
        PickerItem {
            tabs: Vec::new(),
            section: None,
            badge: None,
            actions: Vec::new(),
            opens: false,
            disabled: false,
            detail: None,
            hint: None,

            id: "alpha".into(),
            icon: Some(knot_protocol::IconRef::File {
                file: "alpha.rs".into(),
            }),
            selected: false,
            label: "Alpha".into(),
            description: Some("first".into()),
        },
        PickerItem {
            tabs: Vec::new(),
            section: None,
            badge: None,
            actions: Vec::new(),
            opens: false,
            disabled: false,
            detail: None,
            hint: None,
            icon: None,
            selected: false,
            id: "beta".into(),
            label: "Beta".into(),
            description: Some("second".into()),
        },
    ]
}

fn settle(
    receiver: &mut tokio::sync::oneshot::Receiver<TransientOutcome>,
    cx: &mut TestAppContext,
) -> TransientOutcome {
    let mut outcome = None;
    crate::test_support::wait_until(cx, |_| {
        match receiver.try_recv() {
            Ok(done) => outcome = Some(done),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                panic!("transient sender dropped without an outcome")
            }
        }
        outcome.is_some()
    });
    outcome.unwrap()
}

#[gpui::test]
fn picker_badges_lead_or_end_rows_by_the_picker_side(cx: &mut TestAppContext) {
    for at_end in [false, true] {
        let documents = install_globals(cx);
        let (window, native_window) = empty_product_window(&documents, cx);
        let mut items = picker_items();
        for item in &mut items {
            item.badge = Some(knot_protocol::PickerBadge {
                text: "AB".into(),
                color: "project.color0".into(),
            });
        }
        let _picker = cx
            .update_window(native_window, |_, _, cx| {
                window.update(cx, |window, cx| {
                    window.begin_tabbed_picker(
                        owner(None),
                        "Pick".into(),
                        items,
                        PickerScope {
                            badges_at_end: at_end,
                            ..PickerScope::default()
                        },
                        (None, None),
                        cx,
                    )
                })
            })
            .unwrap()
            .unwrap();
        let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
        crate::test_support::settle(&mut visual);
        let icon = visual.debug_bounds("picker-icon-0").unwrap();
        let badge = visual.debug_bounds("picker-badge-0").unwrap();
        assert_eq!(badge.left() >= icon.right(), at_end);
        let other = visual.debug_bounds("picker-badge-1").unwrap();
        if at_end {
            assert_eq!(other.right(), badge.right(), "badges share a side");
        } else {
            assert_eq!(other.left(), badge.left(), "badges share a side");
        }
    }
}

#[gpui::test]
fn picker_filters_accepts_keyboard_selection_and_restores_focus(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    cx.update_window(native_window, |_, _, cx| {
        window.update(cx, |window, cx| window.focus_active_surface(cx));
    })
    .unwrap();
    let before = cx
        .update_window(native_window, |_, native_window, cx| {
            native_window.focused(cx)
        })
        .unwrap();
    let mut receiver = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_picker(owner(None), "Pick".into(), picker_items(), None, cx)
            })
        })
        .unwrap()
        .unwrap();

    let overlap = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window
                    .begin_input(owner(None), InputSpec::new("Name", String::new()), None, cx)
                    .map(|(receiver, _)| receiver)
            })
        })
        .unwrap();
    assert!(matches!(overlap, Err(TransientError::OperationInProgress)));

    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    crate::test_support::settle(&mut visual);
    assert!(visual.debug_bounds("picker-icon-0").is_some());
    assert!(visual.debug_bounds("picker-icon-1").is_none());
    assert!(visual.debug_bounds("picker-search-icon").is_some());
    let panel = visual.debug_bounds("picker-panel").unwrap();
    crate::app::web_view::assert_overlay(native_window, "picker-panel", &mut visual);
    let row = visual.debug_bounds("picker-row-0").unwrap();
    assert!(row.left() > panel.left() && row.right() < panel.right());
    cx.simulate_input(native_window, "beta");
    cx.simulate_keystrokes(native_window, "enter");
    assert_eq!(
        settle(&mut receiver, cx),
        TransientOutcome::Picker("beta".into(), vec![])
    );
    let after = cx
        .update_window(native_window, |_, native_window, cx| {
            native_window.focused(cx)
        })
        .unwrap();
    assert_eq!(before, after);
}

#[gpui::test]
fn input_and_native_prompts_settle_once(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);

    let mut input = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window
                    .begin_input(owner(None), InputSpec::new("Add path", "seed"), None, cx)
                    .map(|(receiver, _)| receiver)
            })
        })
        .unwrap()
        .unwrap();
    cx.simulate_keystrokes(native_window, "cmd-a");
    cx.simulate_input(native_window, "hello");
    cx.simulate_keystrokes(native_window, "enter");
    assert_eq!(
        settle(&mut input, cx),
        TransientOutcome::Input("hello".into(), None)
    );

    let mut rejected = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_picker(owner(None), "Pick".into(), picker_items(), None, cx)
            })
        })
        .unwrap()
        .unwrap();
    cx.simulate_keystrokes(native_window, "escape");
    assert_eq!(settle(&mut rejected, cx), TransientOutcome::Dismissed);

    let mut confirmed = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_confirmation(
                    Some(owner(None)),
                    PromptText {
                        title: "Remove?".into(),
                        message: Some("fixture".into()),
                    },
                    "Remove".into(),
                    "Cancel".into(),
                    cx,
                )
            })
        })
        .unwrap()
        .unwrap();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Remove");
    assert_eq!(settle(&mut confirmed, cx), TransientOutcome::Confirmed);

    let mut cancelled = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_confirmation(
                    Some(owner(None)),
                    PromptText {
                        title: "Remove?".into(),
                        message: None,
                    },
                    "Remove".into(),
                    "Cancel".into(),
                    cx,
                )
            })
        })
        .unwrap()
        .unwrap();
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(settle(&mut cancelled, cx), TransientOutcome::Dismissed);
}

#[gpui::test]
fn folder_picker_settles_selected_dismissed_and_failed(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().to_path_buf();

    cx.set_global(ApplicationOpenDialog(Arc::new(FixedOpenDialog(
        OpenDialogOutcome::Selected(path.clone()),
    ))));
    let mut selected = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_folder_picker(Some(owner(None)), cx)
            })
        })
        .unwrap()
        .unwrap();
    assert_eq!(settle(&mut selected, cx), TransientOutcome::Folder(path));

    cx.set_global(ApplicationOpenDialog(Arc::new(FixedOpenDialog(
        OpenDialogOutcome::Cancelled,
    ))));
    let mut dismissed = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_folder_picker(Some(owner(None)), cx)
            })
        })
        .unwrap()
        .unwrap();
    assert_eq!(settle(&mut dismissed, cx), TransientOutcome::Dismissed);

    cx.set_global(ApplicationOpenDialog(Arc::new(FixedOpenDialog(
        OpenDialogOutcome::Failed("dialog exploded".into()),
    ))));
    let mut failed = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_folder_picker(Some(owner(None)), cx)
            })
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        settle(&mut failed, cx),
        TransientOutcome::Failed("dialog exploded".into())
    );
}

#[gpui::test]
fn cancellation_matches_the_owner_and_two_windows_stay_independent(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (first_window, first_native_window) = empty_headless_window(&documents, cx);
    let (second_window, second_native_window) = empty_headless_window(&documents, cx);

    let mut first = first_native_window
        .run(cx, |cx| {
            first_window.update(cx, |window, cx| {
                window.begin_picker(owner(None), "First".into(), picker_items(), None, cx)
            })
        })
        .unwrap();
    let mut second = second_native_window
        .run(cx, |cx| {
            second_window.update(cx, |window, cx| {
                window.begin_picker(owner(None), "Second".into(), picker_items(), None, cx)
            })
        })
        .unwrap();

    // Another lifecycle cannot cancel this window's interaction.
    let other = TransientOwner {
        extension: ExtensionId::new(7),
        lifecycle: ExtensionLifecycleId::new(9),
        invocation: None,
        root: None,
    };
    first_window.update(cx, |window, cx| window.cancel_transient(other, cx));
    crate::test_support::settle(cx);
    assert!(first.try_recv().is_err());

    first_window.update(cx, |window, cx| window.cancel_transient(owner(None), cx));
    assert_eq!(settle(&mut first, cx), TransientOutcome::Cancelled);

    // The second window still owns its own interaction.
    type_text(&second_window, "alpha", cx);
    press_keys(&second_window, "enter", cx);
    assert_eq!(
        settle(&mut second, cx),
        TransientOutcome::Picker("alpha".into(), vec![])
    );
}

#[gpui::test]
fn window_closure_releases_the_pending_interaction(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_headless_window(&documents, cx);
    let mut receiver = native_window
        .run(cx, |cx| {
            window.update(cx, |window, cx| {
                window.begin_picker(owner(None), "Pick".into(), picker_items(), None, cx)
            })
        })
        .unwrap();
    window.update(cx, |window, cx| window.end(cx));
    crate::test_support::settle(cx);
    assert_eq!(settle(&mut receiver, cx), TransientOutcome::Cancelled);
}

#[gpui::test]
fn unloading_the_extension_settles_its_transient(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;

    const SOURCE: &str = r#"
import { commands, workbench } from "knot";
await commands.register("transient.await-picker", async () => {
  await workbench.showPicker({ title: "Pick", items: [{ id: "a", label: "A" }] });
});
"#;
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(711), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SOURCE).unwrap();
        cx.spawn(async move |_, _| {
            execution.await.unwrap();
        })
        .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("transient.await-picker")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let pending = dispatch_product_command(&window, native_window, "transient.await-picker", cx);
    wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    crate::test_support::settle(cx);
    cx.read(|cx| assert!(window.read(cx).transient.is_none()));
    assert_ne!(wait_for_command(pending, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_listener_and_a_provider_run_while_a_command_awaits_a_picker(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;

    // The first document opened while the picker is up reaches the picker's
    // package; the second reaches a neighbor that calls the package's provider.
    const ECHO: &str = r#"
import { defineContract, s } from "knot/contract";
export const echo = defineContract("echo", { echo: s.fn(s.string(), s.string()) });
"#;
    const PICKER: &str = r#"
import { commands, workbench } from "knot";
import { echo } from "./contract.js";
let opened = 0;
await echo.serve({ echo: (value) => value });
await workbench.observe(async (event) => {
  if (event.type === "documentOpened" && ++opened === 1) await workbench.writeClipboardText("listener ran");
});
await commands.register("interleave.pick", async () => {
  const result = await workbench.showPicker({ title: "Pick", items: [{ id: "a", label: "A" }] });
  await workbench.writeClipboardText(`picked ${result.kind}`);
});
"#;
    const NEIGHBOR: &str = r#"
import { workbench } from "knot";
import { echo } from "@example/picker";
let opened = 0;
await workbench.observe(async (event) => {
  if (event.type !== "documentOpened" || ++opened !== 2) return;
  await workbench.writeClipboardText(await (await echo.client()).echo("provider ran"));
});
"#;
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let host = cx.update(crate::app::extensions::host::install);
    let picker = ExtensionKey::new(ExtensionId::new(712), ExtensionLifecycleId::new(1));
    let neighbor = ExtensionKey::new(ExtensionId::new(713), ExtensionLifecycleId::new(1));
    let loaded = Arc::new(Mutex::new(0));
    for (key, name, source, contract, required) in [
        (picker, "@example/picker", PICKER, Some(ECHO), None),
        (
            neighbor,
            "@example/neighbor",
            NEIGHBOR,
            None,
            Some(("@example/picker", ECHO)),
        ),
    ] {
        let loaded = loaded.clone();
        host.update(cx, |host, cx| {
            let execution = host
                .load_test_contract_package(key, name, source, contract, required)
                .unwrap();
            cx.spawn(async move |_, _| {
                execution.await.unwrap();
                *loaded.lock().unwrap() += 1;
            })
            .detach();
        });
    }
    wait_for_api_condition(cx, |_| *loaded.lock().unwrap() == 2);
    let pending = dispatch_product_command(&window, native_window, "interleave.pick", cx);
    wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());

    // The package's listener answers while its command still awaits the picker.
    cx.update(|cx| create_untitled_document(&documents, cx));
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard().and_then(|item| item.text()) == Some("listener ran".to_owned())
    });
    // So does its provider, called by another package.
    cx.update(|cx| create_untitled_document(&documents, cx));
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard().and_then(|item| item.text()) == Some("provider ran".to_owned())
    });
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));

    host.update(cx, |host, cx| host.unload(picker, cx).unwrap());
    crate::test_support::settle(cx);
    assert_ne!(wait_for_command(pending, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn context_free_transient_requires_a_target(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;

    const SOURCE: &str = r#"
import { commands, workbench } from "knot";
async function rejects(action, code) {
  try { await action(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
}
await rejects(() => workbench.showPicker({ title: "Pick", items: [] }), "ContextUnavailable");
await rejects(() => workbench.showInput({ title: "Name" }), "ContextUnavailable");
await rejects(() => workbench.showConfirmation({ title: "Sure?" }), "ContextUnavailable");
await commands.register("transient.context-free-ok", () => {});
"#;
    let _documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(712), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SOURCE).unwrap();
        cx.spawn(async move |_, _| {
            execution.await.unwrap();
        })
        .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("transient.context-free-ok")
            .is_ok()
    });
}

fn transient_picker(
    window: &Entity<KnotWindow>,
    cx: &mut TestAppContext,
) -> Entity<crate::app::picker::Picker> {
    cx.read(
        |cx| match window.read(cx).transient.as_ref().unwrap().surface.as_ref() {
            Some(crate::app::transient::TransientSurface::Picker(picker)) => picker.clone(),
            _ => panic!("the transient is not a picker"),
        },
    )
}

pub(super) fn clipboard(cx: &mut TestAppContext) -> Option<String> {
    cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

const PREVIEW_SOURCE: &str = r#"
import { commands, workbench } from "knot";
await commands.register("transient.preview", async () => {
  const seen = [];
  const picked = await workbench.showPicker({
    title: "Pick",
    restoreQuery: true,
    items: [
      { id: "a", label: "Alpha" },
      { id: "b", label: "Beta", detail: "second", hint: "B" },
      { id: "c", label: "Gamma" },
    ],
    onHighlight: async (id) => {
      seen.push(id);
      await workbench.writeClipboardText(seen.join(","));
    },
  });
  await workbench.writeClipboardText(`${seen.join(",")}|${JSON.stringify(picked)}`);
});
await commands.register("transient.plain", async () => {
  await workbench.showPicker({ title: "Plain", items: [{ id: "a", label: "Alpha" }], tabs: [{ id: "all", label: "All" }] });
});
"#;

fn start_preview(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    knot_protocol::ExtensionKey,
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
    crate::app::CommandExecution,
) {
    use knot_protocol::ExtensionKey;

    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(713), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, PREVIEW_SOURCE).unwrap();
        cx.spawn(async move |_, _| {
            execution.await.unwrap();
        })
        .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("transient.preview")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let pending = dispatch_product_command(&window, native_window, "transient.preview", cx);
    // The initial highlight reaches the callback before anything moves.
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref()
            == Some("a")
    });
    (host, key, window, native_window, pending)
}

#[gpui::test]
fn picker_previews_report_the_latest_highlight_then_the_selection(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) = start_preview(cx);
    let picker = transient_picker(&window, cx);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.entry(1).detail.as_deref(), Some("second"));
        assert_eq!(picker.entry(1).hint.as_deref(), Some("B"));
    });
    // Two moves before the extension asks again collapse into the latest.
    picker.update(cx, |picker, cx| {
        picker.move_selection(1, cx);
        picker.move_selection(1, cx);
    });
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref()
            == Some("a,c")
    });
    picker.update(cx, |picker, cx| picker.set_query("zzz", cx));
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref()
            == Some("a,c,")
    });
    picker.update(cx, |picker, cx| {
        picker.set_query("beta", cx);
        picker.confirm(cx);
    });
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text.contains('|'))
    });
    // The confirmation settles the picker; the highlight it raced is dropped.
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"a,c,|{"kind":"selected","id":"b","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn picker_previews_settle_on_dismissal_and_unload(cx: &mut TestAppContext) {
    let (host, key, window, native_window, completion) = start_preview(cx);
    let picker = transient_picker(&window, cx);
    cx.update_window(native_window, |_, _, cx| {
        picker.update(cx, |_, cx| {
            cx.emit(crate::app::picker::PickerEvent::Dismissed)
        });
    })
    .unwrap();
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text.contains('|'))
    });
    assert_eq!(clipboard(cx).as_deref(), Some(r#"a|{"kind":"dismissed"}"#));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);

    // Unloading while the extension awaits the next highlight settles it.
    let pending = dispatch_product_command(&window, native_window, "transient.preview", cx);
    wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    crate::test_support::settle(cx);
    cx.read(|cx| assert!(window.read(cx).transient.is_none()));
    assert_ne!(wait_for_command(pending, cx), CommandOutcome::Completed);
}

fn dismiss_picker(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    completion: crate::app::CommandExecution,
    cx: &mut TestAppContext,
) {
    let picker = transient_picker(window, cx);
    cx.update_window(native_window, |_, _, cx| {
        picker.update(cx, |_, cx| {
            cx.emit(crate::app::picker::PickerEvent::Dismissed)
        });
    })
    .unwrap();
    wait_for_command(completion, cx);
}

fn reopen_preview(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::picker::Picker>,
    crate::app::CommandExecution,
) {
    let pending = dispatch_product_command(window, native_window, "transient.preview", cx);
    wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());
    (transient_picker(window, cx), pending)
}

fn install_root(window: &Entity<KnotWindow>, root: &str, cx: &mut TestAppContext) {
    window.update(cx, |window, cx| {
        window.install_workspace(crate::app::resource::ResourceUri::parse(root).unwrap(), cx);
    });
}

#[gpui::test]
fn a_picker_reopens_with_its_last_query_selected_in_the_same_workspace(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) = start_preview(cx);
    // Without a workspace root nothing is remembered.
    dismiss_picker(&window, native_window, completion, cx);
    install_root(&window, "mem://one/", cx);

    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), ""));
    picker.update(cx, |picker, cx| picker.set_query("bet", cx));
    dismiss_picker(&window, native_window, completion, cx);

    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| {
        assert_eq!(picker.query(cx), "bet");
        assert_eq!(picker.visible_labels(), ["Beta"]);
    });
    // The restored text is selected, so typing replaces it.
    picker.update(cx, |picker, cx| picker.insert_text("g", cx));
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), "g"));
    dismiss_picker(&window, native_window, completion, cx);

    // Another workspace has its own queries.
    install_root(&window, "mem://two/", cx);
    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), ""));
    dismiss_picker(&window, native_window, completion, cx);

    // Clearing the query forgets it.
    install_root(&window, "mem://one/", cx);
    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), "g"));
    picker.update(cx, |picker, cx| picker.set_query("", cx));
    dismiss_picker(&window, native_window, completion, cx);
    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), ""));
    dismiss_picker(&window, native_window, completion, cx);
}

#[gpui::test]
fn pickers_open_empty_when_restoring_queries_is_off(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) = start_preview(cx);
    dismiss_picker(&window, native_window, completion, cx);
    install_root(&window, "mem://one/", cx);
    cx.update(|cx| {
        crate::app::settings::set_boolean(crate::app::settings::PICKER_RESTORE_QUERY, false, cx)
    });

    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.update(cx, |picker, cx| picker.set_query("bet", cx));
    dismiss_picker(&window, native_window, completion, cx);
    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), ""));
    dismiss_picker(&window, native_window, completion, cx);

    // Nothing was stored while it was off.
    cx.update(|cx| {
        crate::app::settings::set_boolean(crate::app::settings::PICKER_RESTORE_QUERY, true, cx)
    });
    let (picker, completion) = reopen_preview(&window, native_window, cx);
    picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), ""));
    dismiss_picker(&window, native_window, completion, cx);
}

#[gpui::test]
fn a_picker_that_does_not_opt_in_opens_empty(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) = start_preview(cx);
    dismiss_picker(&window, native_window, completion, cx);
    install_root(&window, "mem://one/", cx);
    for _ in 0..2 {
        let completion = dispatch_product_command(&window, native_window, "transient.plain", cx);
        wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());
        let picker = transient_picker(&window, cx);
        picker.read_with(cx, |picker, cx| assert_eq!(picker.query(cx), ""));
        picker.update(cx, |picker, cx| picker.set_query("al", cx));
        dismiss_picker(&window, native_window, completion, cx);
    }
}

fn transient_input(
    window: &Entity<KnotWindow>,
    cx: &mut TestAppContext,
) -> Entity<crate::app::transient::InputView> {
    cx.read(
        |cx| match window.read(cx).transient.as_ref().unwrap().surface.as_ref() {
            Some(crate::app::transient::TransientSurface::Input(input)) => input.clone(),
            _ => panic!("the transient is not an input"),
        },
    )
}

fn type_into(
    input: &Entity<crate::app::transient::InputView>,
    texts: &[&str],
    cx: &mut TestAppContext,
) {
    input.update(cx, |input, cx| {
        let field = input.input().clone();
        for text in texts {
            field.update(cx, |field, cx| field.set_text(*text, cx));
        }
    });
}

fn input_message(
    input: &Entity<crate::app::transient::InputView>,
    cx: &gpui::App,
) -> Option<String> {
    input.read(cx).message().map(str::to_string)
}

fn completion_labels(
    input: &Entity<crate::app::transient::InputView>,
    cx: &gpui::App,
) -> Vec<String> {
    input
        .read(cx)
        .items()
        .iter()
        .map(|item| item.label.clone())
        .collect()
}

fn press(
    input: &Entity<crate::app::transient::InputView>,
    key: &str,
    cx: &mut TestAppContext,
) -> bool {
    let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
    input.update(cx, |input, cx| input.key_down(&keystroke, cx))
}

fn field_text(input: &Entity<crate::app::transient::InputView>, cx: &gpui::App) -> String {
    input.read(cx).text(cx)
}

const LIVE_INPUT_SOURCE: &str = r#"
import { commands, completion, editor, history, keymaps, workbench } from "knot";
await commands.register("transient.live-input", async () => {
  const seen = [];
  const result = await workbench.showInput({
    title: "Line",
    value: "1",
    onChange: async (value) => {
      seen.push(value);
      await workbench.writeClipboardText(seen.join(","));
      return value === "" ? null : `message ${value}`;
    },
  });
  await workbench.writeClipboardText(`${seen.join(",")}|${JSON.stringify(result)}`);
});
await commands.register("transient.failing-input", async () => {
  const seen = [];
  try {
    await workbench.showInput({
      title: "Line",
      onChange: async (value) => {
        seen.push(value);
        await workbench.writeClipboardText(seen.join(","));
        if (value === "x") throw new Error("boom");
        return `ok ${value}`;
      },
    });
  } catch (error) {
    await workbench.writeClipboardText(`caught ${error.message}|${seen.join(",")}`);
    return;
  }
  await workbench.writeClipboardText("not rethrown");
});
const WORDS = ["alpha", "alps", "beta"];
await commands.register("transient.completing-input", async () => {
  const result = await workbench.showInput({
    title: "Word",
    onChange: async (value) => {
      const found = await completion.match(value, WORDS, { styles: ["prefix"] });
      return {
        items: found.map(({ index, ranges }) => ({
          label: WORDS[index],
          value: WORDS[index],
          description: "word",
          hint: `#${index}`,
          icon: WORDS[index] === "beta" ? { folder: "beta" } : { file: WORDS[index] },
          matches: ranges,
          descriptionMatches: [[0, 1]],
        })),
      };
    },
  });
  await workbench.writeClipboardText(JSON.stringify(result));
});
await commands.register("transient.match", async () => {
  const found = await completion.match("set", ["xset", "set", "résetté"]);
  await workbench.writeClipboardText(JSON.stringify(found));
});
await commands.register("transient.history", async () => {
  for (const id of ["c", "b", "c"]) await history.record("things", id);
  const ordered = await history.order("things", ["a", "b", "c", "d"].map((id) => ({ id })));
  await workbench.writeClipboardText(
    `${(await history.recent("things")).join(",")}|${ordered.map((item) => item.id).join(",")}`,
  );
});
await commands.register("transient.malformed-input", async () => {
  try {
    await workbench.showInput({ title: "Word", onChange: () => ({ items: "nope" }) });
  } catch (error) {
    await workbench.writeClipboardText(`caught ${error.message}`);
    return;
  }
  await workbench.writeClipboardText("not rethrown");
});
await commands.register("transient.query", async () => {
  const seen = [];
  const result = await workbench.showPicker({
    title: "Query",
    onQuery: async (query) => {
      seen.push(query);
      await workbench.writeClipboardText(seen.join(","));
      return [
        { id: `${query}-1`, label: `one ${query}`, description: "dir", labelMatches: [[0, 3]] },
        { id: `${query}-2`, label: `two ${query}`, descriptionMatches: [[0, 1]] },
      ];
    },
  });
  await workbench.writeClipboardText(`${seen.join(",")}|${JSON.stringify(result)}`);
});
const TABS = [
  { id: "all", label: "All" },
  { id: "files", label: "Files" },
  { id: "actions", label: "Actions" },
];
await commands.register("transient.tabbed-query", async () => {
  const result = await workbench.showPicker({
    title: "Tabs",
    tabs: TABS,
    onQuery: (query, tab) => [{ id: `${tab}:${query}`, label: `${tab}:${query}` }],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.tabbed-initial", async () => {
  const result = await workbench.showPicker({
    title: "Tabs",
    tabs: TABS,
    initialTab: "files",
    onQuery: (query, tab) => [{ id: `${tab}:${query}`, label: `${tab}:${query}` }],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.tabbed-items", async () => {
  const result = await workbench.showPicker({
    title: "Tabs",
    tabs: TABS,
    items: [
      { id: "a", label: "Anywhere" },
      { id: "f", label: "File", tabs: ["all", "files"] },
      { id: "x", label: "Action", tabs: ["all", "actions"] },
    ],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.sectioned", async () => {
  const result = await workbench.showPicker({
    title: "Sections",
    tabs: TABS,
    sections: [{ id: "open", label: "Open" }, { id: "recent", label: "Recent" }],
    items: [
      { id: "r", label: "Recent file", section: "recent", tabs: ["all", "files"] },
      { id: "o", label: "Open file", section: "open", badge: { text: "OF", color: "project.color0" } },
      { id: "a", label: "Open action", tabs: ["all", "actions"] },
    ],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.answered-sections", async () => {
  const result = await workbench.showPicker({
    title: "Answered sections",
    sections: [{ id: "declared", label: "Declared" }],
    onQuery: (query) => {
      if (query === "") return [{ id: "d", label: "declared row", section: "declared" }];
      return {
        rows: [
          { id: "a1", label: `a ${query}`, section: "a.rs" },
          { id: "a2", label: `a2 ${query}`, section: "a.rs" },
          { id: "b1", label: `b ${query}`, section: "b.rs" },
        ],
        sections: [{ id: "a.rs", label: "a.rs" }, { id: "b.rs", label: "src/b.rs" }],
      };
    },
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.toggles", async () => {
  keymaps.bind("ctrl-c", { name: "picker.toggle", arguments: { toggle: "case" } }, { view: "picker" });
  const result = await workbench.showPicker({
    title: "Toggles",
    toggles: [
      { id: "case", icon: "toggle.case", tooltip: "Match Case" },
      { id: "word", icon: "toggle.word", toggled: true },
    ],
    onQuery: (query, tab, toggled) => [{ id: toggled.join("+") || "none", label: `${query}:${toggled.join("+")}` }],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.accepts-query", async () => {
  keymaps.bind("ctrl-c", { name: "picker.toggle", arguments: { toggle: "case" } }, { view: "picker" });
  const result = await workbench.showPicker({
    title: "Accepts query",
    acceptsQuery: true,
    toggles: [{ id: "case", icon: "toggle.case" }],
    onQuery: (query) => {
      if (query === "" || query === "zip") return { rows: [], footer: "open a tab" };
      if (query === "none") return [{ id: "message", label: "No matches", disabled: true }];
      return { rows: [{ id: "m1", label: `${query} 1` }, { id: "m2", label: `${query} 2` }], footer: "2 of 9" };
    },
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.actions", async () => {
  keymaps.bind("ctrl-r", { name: "picker.run-action", arguments: { action: "rename" } }, { view: "picker" });
  const result = await workbench.showPicker({
    title: "Actions",
    actions: [{ id: "open", label: "Open" }, { id: "rename", label: "Rename" }],
    items: [
      { id: "a", label: "alpha", actions: ["open", "rename"] },
      { id: "b", label: "beta" },
    ],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.nested", async () => {
  const highlights = [];
  const result = await workbench.showPicker({
    title: "Top",
    items: [{ id: "repo", label: "Repo", opens: true }, { id: "leaf", label: "Leaf" }],
    onHighlight: (id, path) => { highlights.push(`${id}@${path.join("/")}`); },
    onOpen: (path) => {
      if (path.join("/") === "repo") {
        return {
          title: "Repo",
          actions: [{ id: "drop", label: "Drop" }],
          items: [
            { id: "pull", label: "Pull" },
            { id: "branches", label: "Branches", opens: true, actions: ["drop"] },
          ],
        };
      }
      return { title: "Branches", onQuery: (query) => [{ id: `b:${query}`, label: `branch ${query}` }] };
    },
  });
  await workbench.writeClipboardText(`${highlights.join(",")}|${JSON.stringify(result)}`);
});
await commands.register("transient.deep", async () => {
  const result = await workbench.showPicker({
    title: "Top",
    query: "q",
    path: ["repo", "branches"],
    items: [{ id: "repo", label: "Repo", opens: true }],
    onOpen: (path) => path.length === 1
      ? { title: "Repo", items: [{ id: "branches", label: "Branches", opens: true }] }
      : { title: "Branches", items: [{ id: "main", label: "main" }, { id: "qux", label: "qux" }] },
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.opens-without-handler", async () => {
  try {
    await workbench.showPicker({ title: "Top", items: [{ id: "a", label: "A", opens: true }] });
  } catch (error) {
    await workbench.writeClipboardText(`|${error.message}`);
  }
});
await commands.register("transient.disabled", async () => {
  const result = await workbench.showPicker({
    title: "Disabled",
    actions: [{ id: "forget", label: "Forget" }],
    items: [
      { id: "a", label: "alpha", disabled: true, actions: ["forget"] },
      { id: "b", label: "beta" },
    ],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.initial-query", async () => {
  const result = await workbench.showPicker({
    title: "Query",
    query: "be",
    items: [{ id: "a", label: "alpha" }, { id: "b", label: "beta" }],
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.tabbed-rebound", async () => {
  keymaps.bind("ctrl-j", { name: "picker.next-tab" }, { view: "picker" });
  await workbench.showPicker({
    title: "Tabs",
    tabs: TABS,
    onQuery: (query, tab) => [{ id: tab, label: tab }],
  });
});
await commands.register("transient.failing-query", async () => {
  const seen = [];
  try {
    await workbench.showPicker({
      title: "Query",
      onQuery: async (query) => {
        seen.push(query);
        await workbench.writeClipboardText(seen.join(","));
        if (query === "x") throw new Error("boom");
        return [{ id: query, label: `row ${query}` }];
      },
    });
  } catch (error) {
    await workbench.writeClipboardText(`caught ${error.message}|${seen.join(",")}`);
    return;
  }
  await workbench.writeClipboardText("not rethrown");
});
// Each answer waits until the clipboard lists its value in brackets.
async function released(value) {
  while (!((await workbench.readClipboardText()) ?? "").includes(`[${value}]`)) {}
}
// Answers twice, the second time after a timer, and notes the closed ones.
const closed = [];
const closing = [];
const streamed = (list) => async function* (query) {
  const { promise, resolve: noted } = Promise.withResolvers();
  closing.push(promise);
  const rows = (...ids) => ids.map((id) => ({ id, label: `${id} ${list}${query}`, opens: id === "open" }));
  try {
    yield query === "late" || query === "none" ? [] : query === "open" ? rows("open") : rows("a", "b");
    if (query === "tab") {
      yield { rows: rows("t"), tab: "files" };
      yield rows("never");
    }
    await new Promise((done) => setTimeout(done, 10));
    if (query === "fail") throw new Error("boom");
    if (query !== "none") yield rows("z", "a", "b", "c");
  } finally {
    closed.push(`[${list}${query}]`);
    await workbench.writeClipboardText(`closed ${closed.join("")}`);
    noted();
  }
};
await commands.register("transient.streamed", async () => {
  try {
    const result = await workbench.showPicker({
      title: "Streamed",
      acceptsQuery: true,
      tabs: TABS,
      onQuery: streamed(""),
      onOpen: () => ({ title: "Level", onQuery: streamed("level") }),
    });
    // A list closing late must not write its note over the outcome.
    if (result.kind !== "dismissed") await Promise.all(closing);
    await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
    // Stay alive for the note of a list closed by settling.
    if (result.kind === "dismissed") await new Promise((done) => setTimeout(done, 20));
  } catch (error) {
    await workbench.writeClipboardText(`|caught ${error.message}`);
  }
});
await commands.register("transient.stale-query", async () => {
  await workbench.showPicker({
    title: "Query",
    onQuery: async (query) => {
      await released(query);
      return [{ id: query, label: `row ${query}` }];
    },
  });
});
await commands.register("transient.stale-input", async () => {
  await workbench.showInput({
    title: "Word",
    onChange: async (value) => {
      await workbench.writeClipboardText(`waiting ${value}`);
      while ((await workbench.readClipboardText()) !== `go ${value}`) {}
      return { message: `for ${value}`, items: [{ label: value, value }] };
    },
  });
});
await commands.register("transient.superseded-throw", async () => {
  const result = await workbench.showPicker({
    title: "Query",
    onQuery: async (query) => {
      if (query === "") {
        await released("");
        throw new Error("boom");
      }
      return [{ id: query, label: `row ${query}` }];
    },
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
await commands.register("transient.late-query", async ({ target }) => {
  const outcome = () => editor.activeBuffer(target).then(() => "ok", (error) => error.code);
  let live = null;
  await workbench.showPicker({
    title: "Query",
    onQuery: async (query) => {
      if (query === "late") {
        await workbench.writeClipboardText("waiting late");
        await released("late");
        await workbench.writeClipboardText(`late ${live} ${await outcome()}`);
      } else {
        live = await outcome();
      }
      return [{ id: query, label: `row ${query}` }];
    },
  });
  await workbench.writeClipboardText("settled");
  while (!((await workbench.readClipboardText()) ?? "").startsWith("late ")) {}
});
// The log of the command-row commands, written whole on each entry.
const log = [];
async function note(entry) {
  log.push(entry);
  await workbench.writeClipboardText(log.join(";"));
}
await commands.register("transient.child-picker", async () => {
  const result = await workbench.showPicker({
    title: "Child",
    items: [{ id: "c1", label: "C1" }, { id: "c2", label: "C2" }],
  });
  // Work after the choice, as running a task does, outlives the picker.
  for (let turn = 0; turn < 20; turn++) await workbench.readClipboardText();
  await note(`child ${JSON.stringify(result)}`);
}, { opens: true });
await commands.register("transient.child-nothing", async () => {
  await note("nothing ran");
}, { opens: true });
await commands.register("transient.command-row", async () => {
  const listed = (await commands.list()).filter((command) => command.opens).map((command) => command.name);
  await note(`opens ${listed.sort().join(",")}`);
  const result = await workbench.showPicker({
    title: "Top",
    onQuery: () => [
      { id: "a", label: "Alpha" },
      { id: "child", label: "Child", command: "transient.child-picker" },
      { id: "none", label: "None", command: "transient.child-nothing" },
    ],
    onCommand: (id, path) => note(`accepted ${id}@${path.join("/")}`),
  });
  await note(`top ${JSON.stringify(result)}`);
});
// Registered last: the tests start once it is live.
await commands.register("transient.slow-query", async () => {
  const result = await workbench.showPicker({
    title: "Query",
    onQuery: async (query) => {
      if (query === "slow") await new Promise(() => {});
      return [{ id: query, label: `row ${query}` }];
    },
  });
  await workbench.writeClipboardText(`|${JSON.stringify(result)}`);
});
"#;

fn start_live_input(
    name: &'static str,
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    knot_protocol::ExtensionKey,
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
    crate::app::CommandExecution,
) {
    let (host, key, window, native_window) = live_window(cx);
    let pending = dispatch_product_command(&window, native_window, name, cx);
    wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());
    (host, key, window, native_window, pending)
}

thread_local! {
    static STORAGE: std::cell::RefCell<Vec<tempfile::TempDir>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn live_window(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    knot_protocol::ExtensionKey,
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
) {
    use knot_protocol::ExtensionKey;

    let documents = install_globals(cx);
    cx.update(crate::app::commands::keymaps::install);
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(714), ExtensionLifecycleId::new(1));
    let storage = tempfile::tempdir().unwrap();
    let root = storage.path().to_owned();
    // The directory lives as long as the test's thread.
    STORAGE.with(|kept| kept.borrow_mut().push(storage));
    host.update(cx, |host, cx| host.set_test_storage_root(root, cx));
    host.update(cx, |host, cx| {
        let execution = host
            .load_test_source_with_storage(key, LIVE_INPUT_SOURCE, "@test/live-input")
            .unwrap();
        cx.spawn(async move |_, _| {
            execution.await.unwrap();
        })
        .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("transient.slow-query")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    (host, key, window, native_window)
}

#[gpui::test]
fn live_input_reports_the_latest_value_and_shows_returned_messages(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) = start_live_input("transient.live-input", cx);
    let input = transient_input(&window, cx);
    // The initial value reaches the callback, and its message shows once the
    // extension pulls again.
    wait_for_api_condition(cx, |cx| {
        input_message(&input, cx).as_deref() == Some("message 1")
    });
    assert_eq!(clipboard(cx).as_deref(), Some("1"));
    // Two edits before the extension asks again collapse into the latest.
    type_into(&input, &["12", "123"], cx);
    wait_for_api_condition(cx, |cx| {
        input_message(&input, cx).as_deref() == Some("message 123")
    });
    assert_eq!(clipboard(cx).as_deref(), Some("1,123"));
    // Returning nothing clears the message.
    type_into(&input, &[""], cx);
    wait_for_api_condition(cx, |cx| input_message(&input, cx).is_none());
    type_into(&input, &["42"], cx);
    wait_for_api_condition(cx, |cx| {
        input_message(&input, cx).as_deref() == Some("message 42")
    });
    input.update(cx, |_, cx| {
        cx.emit(crate::app::transient::InputEvent::Accepted {
            value: "42".into(),
            highlighted: None,
        })
    });
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text.contains('|'))
    });
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"1,123,,42|{"kind":"accepted","value":"42","highlighted":null}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_throwing_change_callback_stops_and_rethrows_once_the_input_settles(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) =
        start_live_input("transient.failing-input", cx);
    let input = transient_input(&window, cx);
    wait_for_api_condition(cx, |cx| input_message(&input, cx).as_deref() == Some("ok "));
    type_into(&input, &["x"], cx);
    wait_for_api_condition(cx, |cx| input_message(&input, cx).is_none());
    // The input stays open and later values reach no callback.
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));
    type_into(&input, &["y"], cx);
    crate::test_support::settle(cx);
    input.update(cx, |_, cx| {
        cx.emit(crate::app::transient::InputEvent::Dismissed)
    });
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text.contains('|'))
    });
    assert_eq!(clipboard(cx).as_deref(), Some("caught boom|,x"));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn live_input_settles_on_dismissal_and_unload(cx: &mut TestAppContext) {
    let (host, key, window, native_window, completion) =
        start_live_input("transient.live-input", cx);
    let input = transient_input(&window, cx);
    wait_for_api_condition(cx, |cx| {
        input_message(&input, cx).as_deref() == Some("message 1")
    });
    input.update(cx, |_, cx| {
        cx.emit(crate::app::transient::InputEvent::Dismissed)
    });
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text.contains('|'))
    });
    assert_eq!(clipboard(cx).as_deref(), Some(r#"1|{"kind":"dismissed"}"#));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);

    // Unloading while the extension awaits the next value settles it.
    let pending = dispatch_product_command(&window, native_window, "transient.live-input", cx);
    wait_for_api_condition(cx, |cx| window.read(cx).transient.is_some());
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    crate::test_support::settle(cx);
    cx.read(|cx| assert!(window.read(cx).transient.is_none()));
    assert_ne!(wait_for_command(pending, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn input_completions_show_and_an_empty_answer_hides_them(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, _completion) =
        start_live_input("transient.completing-input", cx);
    let input = transient_input(&window, cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx).len() == 3);
    cx.read(|cx| assert_eq!(input.read(cx).selected(), 0));
    type_into(&input, &["al"], cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx) == ["alpha", "alps"]);
    cx.read(|cx| {
        let items = input.read(cx).items();
        assert_eq!(items[0].matches, Some(vec![[0, 2]]));
        assert_eq!(items[0].description.as_deref(), Some("word"));
        assert_eq!(items[0].hint.as_deref(), Some("#0"));
        assert_eq!(items[0].description_matches, Some(vec![[0, 1]]));
        assert_eq!(
            items[0].icon,
            Some(knot_protocol::IconRef::File {
                file: "alpha".into()
            })
        );
    });
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    crate::test_support::settle(&mut visual);
    for index in 0..2 {
        assert!(
            visual
                .debug_bounds(format!("picker-icon-{index}").leak())
                .is_some(),
            "completion {index} paints its icon"
        );
        assert!(
            visual
                .debug_bounds(format!("picker-row-{index}").leak())
                .is_some(),
            "completion {index} paints as a picker row"
        );
    }
    type_into(&input, &["zz"], cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx).is_empty());
}

#[gpui::test]
fn the_completion_highlight_moves_and_wraps(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, _completion) =
        start_live_input("transient.completing-input", cx);
    let input = transient_input(&window, cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx).len() == 3);
    let selected = |cx: &mut TestAppContext| cx.read(|cx| input.read(cx).selected());
    assert!(press(&input, "up", cx));
    assert_eq!(selected(cx), 2);
    assert!(press(&input, "down", cx));
    assert_eq!(selected(cx), 0);
    assert!(press(&input, "ctrl-n", cx));
    assert_eq!(selected(cx), 1);
    assert!(press(&input, "ctrl-p", cx));
    assert_eq!(selected(cx), 0);
}

#[gpui::test]
fn tab_accepts_the_highlighted_completion_and_the_next_answer_replaces_the_list(
    cx: &mut TestAppContext,
) {
    let (_host, _key, window, _window, _completion) =
        start_live_input("transient.completing-input", cx);
    let input = transient_input(&window, cx);
    type_into(&input, &["a"], cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx) == ["alpha", "alps"]);
    assert!(press(&input, "down", cx));
    assert!(press(&input, "tab", cx));
    cx.read(|cx| assert_eq!(field_text(&input, cx), "alps"));
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx) == ["alps"]);
    cx.read(|cx| assert_eq!(input.read(cx).selected(), 0));
}

#[gpui::test]
fn enter_submits_the_typed_text_with_a_row_highlighted(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) =
        start_live_input("transient.completing-input", cx);
    let input = transient_input(&window, cx);
    type_into(&input, &["al"], cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx) == ["alpha", "alps"]);
    assert!(press(&input, "down", cx));
    assert!(press(&input, "enter", cx));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"{"kind":"accepted","value":"al","highlighted":1}"#)
    );
}

#[gpui::test]
fn enter_with_no_list_reports_no_highlighted_completion(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) =
        start_live_input("transient.completing-input", cx);
    let input = transient_input(&window, cx);
    type_into(&input, &["zz"], cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx).is_empty());
    assert!(press(&input, "enter", cx));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"{"kind":"accepted","value":"zz","highlighted":null}"#)
    );
}

#[gpui::test]
fn tab_without_a_list_does_nothing(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, _completion) =
        start_live_input("transient.completing-input", cx);
    let input = transient_input(&window, cx);
    type_into(&input, &["zz"], cx);
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx).is_empty());
    assert!(press(&input, "tab", cx));
    cx.read(|cx| assert_eq!(field_text(&input, cx), "zz"));
}

#[gpui::test]
fn feedback_for_older_text_is_dropped(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, _completion) = start_live_input("transient.stale-input", cx);
    let input = transient_input(&window, cx);
    wait_for_api_condition(cx, |cx| clipboard_is(cx, "waiting "));
    type_into(&input, &["al"], cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("go ".into()));
    // The answer for the empty field is delivered while the field says "al".
    wait_for_api_condition(cx, |cx| clipboard_is(cx, "waiting al"));
    cx.read(|cx| {
        assert!(completion_labels(&input, cx).is_empty());
        assert_eq!(input.read(cx).message(), None);
    });
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("go al".into()));
    wait_for_api_condition(cx, |cx| completion_labels(&input, cx) == ["al"]);
    cx.read(|cx| assert_eq!(input.read(cx).message(), Some("for al")));
}

fn picker_labels(picker: &Entity<crate::app::picker::Picker>, cx: &gpui::App) -> Vec<String> {
    let picker = picker.read(cx);
    picker
        .visible_entries()
        .into_iter()
        .map(|entry| picker.entry(entry).label.clone())
        .collect()
}

fn clipboard_has_outcome(cx: &gpui::App) -> bool {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .is_some_and(|text| text.contains('|'))
}

#[gpui::test]
fn a_queried_picker_shows_the_rows_answering_each_query(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) = start_live_input("transient.query", cx);
    let picker = transient_picker(&window, cx);
    // The empty query is answered first, and the rows keep their ranges.
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["one ", "two "]);
    picker.read_with(cx, |picker, _| {
        #[allow(clippy::single_range_in_vec_init)]
        let expected = vec![0..3];
        assert_eq!(picker.entry(0).label_matches, expected);
        assert_eq!(
            picker.entry(1).description_matches,
            Vec::<std::ops::Range<usize>>::new()
        );
    });
    // Queries typed before the extension asks again collapse into the latest.
    picker.update(cx, |picker, cx| {
        picker.set_query("a", cx);
        picker.set_query("ab", cx);
    });
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["one ab", "two ab"]);
    // Confirming names the supplied row.
    picker.update(cx, |picker, cx| {
        picker.move_selection(1, cx);
        picker.confirm(cx);
    });
    wait_for_api_condition(cx, clipboard_has_outcome);
    let text = clipboard(cx).unwrap();
    assert!(
        text.ends_with(r#"|{"kind":"selected","id":"ab-2","path":[]}"#),
        "{text}"
    );
    assert!(text.starts_with(',') && text.contains("ab|"), "{text}");
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn an_answer_with_sections_replaces_the_pickers_sections(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.answered-sections", cx);
    let picker = transient_picker(&window, cx);
    let shown = |cx: &gpui::App| picker.read(cx).shown_lines();
    // Rows alone group by the declared sections.
    wait_for_api_condition(cx, |cx| shown(cx) == ["# Declared", "declared row"]);
    picker.update(cx, |picker, cx| picker.set_query("x", cx));
    wait_for_api_condition(cx, |cx| {
        shown(cx) == ["# a.rs", "a x", "a2 x", "# src/b.rs", "b x"]
    });
    // The highlight skips the header between the answer's sections.
    cx.simulate_keystrokes(native_window, "down down enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"b1","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn picker_toggles_flip_by_key_or_click_and_ask_for_the_rows_again(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.toggles", cx);
    let picker = transient_picker(&window, cx);
    // A toggle may start on.
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == [":word"]);
    cx.simulate_keystrokes(native_window, "ctrl-c");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == [":case+word"]);
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    crate::test_support::settle(&mut visual);
    let word = visual.debug_bounds("picker-toggle-word").unwrap();
    visual.simulate_click(word.center(), gpui::Modifiers::none());
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == [":case"]);
    // The query is asked with the toggles as they stand.
    picker.update(cx, |picker, cx| picker.set_query("q", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["q:case"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"case","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn the_footer_follows_the_answer_and_the_alternate_key_settles_with_the_query(
    cx: &mut TestAppContext,
) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.accepts-query", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker.read(cx).footer() == Some("open a tab"));
    picker.update(cx, |picker, cx| picker.set_query("x", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["x 1", "x 2"]);
    assert_eq!(
        cx.read(|cx| picker.read(cx).footer().map(str::to_owned))
            .as_deref(),
        Some("2 of 9")
    );
    // An answer without a footer clears it.
    picker.update(cx, |picker, cx| picker.set_query("none", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["No matches"]);
    assert_eq!(
        cx.read(|cx| picker.read(cx).footer().map(str::to_owned)),
        None
    );
    picker.update(cx, |picker, cx| picker.set_query("x", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["x 1", "x 2"]);
    cx.simulate_keystrokes(native_window, "ctrl-c");
    crate::test_support::settle(cx);
    cx.simulate_keystrokes(native_window, "down secondary-enter");
    settled_with(
        r#"|{"kind":"query","query":"x","toggled":["case"],"highlighted":"m2","path":[]}"#,
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

fn settles_with_the_query(keys: &str, query: &str, cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.accepts-query", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker.read(cx).footer() == Some("open a tab"));
    cx.simulate_keystrokes(native_window, keys);
    settled_with(
        &format!(
            r#"|{{"kind":"query","query":"{query}","toggled":[],"highlighted":null,"path":[]}}"#
        ),
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn the_alternate_key_settles_an_empty_query_with_no_row(cx: &mut TestAppContext) {
    settles_with_the_query("secondary-enter", "", cx);
}

#[gpui::test]
fn the_alternate_key_settles_on_a_disabled_row_without_naming_it(cx: &mut TestAppContext) {
    settles_with_the_query("n o n e secondary-enter", "none", cx);
}

#[gpui::test]
fn enter_settles_the_query_when_no_row_matches(cx: &mut TestAppContext) {
    settles_with_the_query("z i p enter", "zip", cx);
}

#[gpui::test]
fn a_throwing_query_callback_stops_and_rethrows_once_the_picker_settles(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) =
        start_live_input("transient.failing-query", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row "]);
    picker.update(cx, |picker, cx| picker.set_query("x", cx));
    wait_for_api_condition(cx, |cx| clipboard_is(cx, ",x"));
    // The picker stays open and later queries reach no callback.
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));
    picker.update(cx, |picker, cx| picker.set_query("y", cx));
    crate::test_support::settle(cx);
    picker.update(cx, |_, cx| {
        cx.emit(crate::app::picker::PickerEvent::Dismissed)
    });
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(clipboard(cx).as_deref(), Some("caught boom|,x"));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn rows_for_an_older_query_are_dropped(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, _completion) = start_live_input("transient.stale-query", cx);
    let picker = transient_picker(&window, cx);
    // The rows for "al" arrive while those for the empty query are still
    // pending, and the empty query's rows arriving last are dropped.
    picker.update(cx, |picker, cx| picker.set_query("al", cx));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("[al]".into()));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row al"]);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("[al][]".into()));
    crate::test_support::settle(cx);
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["row al"]);
}

/// The streamed picker showing its first answer to `query`.
fn streamed_picker(
    query: &str,
    rows: &[&str],
    cx: &mut TestAppContext,
) -> (
    Entity<KnotWindow>,
    Entity<crate::app::picker::Picker>,
    crate::app::CommandExecution,
) {
    let (_host, _key, window, _window, completion) = start_live_input("transient.streamed", cx);
    let picker = transient_picker(&window, cx);
    if !query.is_empty() {
        picker.update(cx, |picker, cx| picker.set_query(query, cx));
    }
    wait_for_api_condition(cx, |cx| {
        !picker.read(cx).awaits_first_answer(cx) && picker_labels(&picker, cx) == rows
    });
    (window, picker, completion)
}

/// Let the streamed lists give their second answers.
fn release(cx: &mut TestAppContext) {
    crate::test_support::settle(cx);
    crate::test_support::advance(cx, std::time::Duration::from_millis(10));
}

/// Whether the answers to `query` were closed, as the clipboard last tells.
fn answers_closed(query: &str, cx: &mut TestAppContext) -> bool {
    clipboard(cx)
        .is_some_and(|text| text.starts_with("closed ") && text.contains(&format!("[{query}]")))
}

fn dismiss(picker: &Entity<crate::app::picker::Picker>, cx: &mut TestAppContext) {
    picker.update(cx, |_, cx| {
        cx.emit(crate::app::picker::PickerEvent::Dismissed)
    });
}

#[gpui::test]
fn later_answers_to_a_query_replace_the_rows_and_keep_the_highlighted_one(cx: &mut TestAppContext) {
    let (_window, picker, completion) = streamed_picker("", &["a ", "b "], cx);
    picker.update(cx, |picker, cx| picker.move_selection(1, cx));
    release(cx);
    wait_for_api_condition(cx, |cx| {
        picker_labels(&picker, cx) == ["z ", "a ", "b ", "c "]
    });
    crate::test_support::settle(cx);
    assert!(answers_closed("", cx));
    picker.update(cx, |picker, cx| picker.confirm(cx));
    settled_with(r#"|{"kind":"selected","id":"b","path":[]}"#, cx);
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_new_query_ends_the_answers_to_the_one_before(cx: &mut TestAppContext) {
    let (_window, picker, _completion) = streamed_picker("", &["a ", "b "], cx);
    picker.update(cx, |picker, cx| picker.set_query("x", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["a x", "b x"]);
    release(cx);
    crate::test_support::settle(cx);
    assert!(answers_closed("", cx));
    crate::test_support::settle(cx);
    // The rows are the new query's second answer, whichever came last.
    assert_eq!(
        cx.read(|cx| picker_labels(&picker, cx)),
        ["z x", "a x", "b x", "c x"]
    );
}

#[gpui::test]
fn settling_the_picker_ends_its_answers(cx: &mut TestAppContext) {
    let (_window, picker, completion) = streamed_picker("", &["a ", "b "], cx);
    // The second answer is being waited for.
    crate::test_support::settle(cx);
    dismiss(&picker, cx);
    settled_with(r#"|{"kind":"dismissed"}"#, cx);
    release(cx);
    assert!(answers_closed("", cx));
    release(cx);
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_failure_after_a_first_answer_keeps_its_rows_and_rethrows(cx: &mut TestAppContext) {
    let (window, picker, completion) = streamed_picker("fail", &["a fail", "b fail"], cx);
    release(cx);
    crate::test_support::settle(cx);
    assert!(answers_closed("fail", cx));
    crate::test_support::settle(cx);
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));
    assert_eq!(
        cx.read(|cx| picker_labels(&picker, cx)),
        ["a fail", "b fail"]
    );
    dismiss(&picker, cx);
    settled_with("|caught boom", cx);
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

fn enter_waits_past_an_empty_answer(query: &str, outcome: &str, cx: &mut TestAppContext) {
    let (window, picker, completion) = streamed_picker(query, &[], cx);
    picker.update(cx, |picker, cx| picker.confirm(cx));
    crate::test_support::settle(cx);
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));
    release(cx);
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert_eq!(clipboard(cx).as_deref(), Some(outcome));
}

#[gpui::test]
fn enter_waits_for_the_first_answer_with_rows(cx: &mut TestAppContext) {
    enter_waits_past_an_empty_answer("late", r#"|{"kind":"selected","id":"z","path":[]}"#, cx);
}

#[gpui::test]
fn enter_settles_the_query_once_the_last_answer_has_no_rows(cx: &mut TestAppContext) {
    enter_waits_past_an_empty_answer(
        "none",
        r#"|{"kind":"query","query":"none","toggled":[],"highlighted":null,"path":[]}"#,
        cx,
    );
}

#[gpui::test]
fn an_answer_that_switches_the_tab_is_the_last(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, _completion) = start_live_input("transient.streamed", cx);
    let picker = transient_picker(&window, cx);
    picker.update(cx, |picker, cx| picker.set_query("tab", cx));
    crate::test_support::settle(cx);
    assert!(answers_closed("tab", cx));
    crate::test_support::settle(cx);
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["t tab"]);
    assert_eq!(
        picker.read_with(cx, |picker, _| picker.active_tab_id()),
        Some("files".into())
    );
}

#[gpui::test]
fn a_nested_list_streams_and_going_back_asks_the_unfinished_list_again(cx: &mut TestAppContext) {
    let (_window, picker, _completion) = streamed_picker("open", &["open open"], cx);
    picker.update(cx, |picker, cx| picker.confirm(cx));
    wait_for_api_condition(cx, |cx| {
        picker_labels(&picker, cx) == ["a level", "b level"]
    });
    release(cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx).len() == 4);
    picker.update(cx, |picker, cx| assert!(picker.pop_level(cx)));
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["open open"]);
    crate::test_support::settle(cx);
    release(cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx).len() == 4);
}

#[gpui::test]
fn a_throw_from_a_superseded_query_is_dropped(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) =
        start_live_input("transient.superseded-throw", cx);
    let picker = transient_picker(&window, cx);
    picker.update(cx, |picker, cx| picker.set_query("ab", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row ab"]);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("[]".into()));
    crate::test_support::settle(cx);
    // Later queries still reach the callback.
    picker.update(cx, |picker, cx| picker.set_query("cd", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row cd"]);
    picker.update(cx, |picker, cx| picker.confirm(cx));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"cd","path":[]}"#)
    );
}

#[gpui::test]
fn a_query_running_after_the_picker_settles_loses_the_command_target(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) = start_live_input("transient.late-query", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row "]);
    picker.update(cx, |picker, cx| picker.set_query("late", cx));
    wait_for_api_condition(cx, |cx| clipboard_is(cx, "waiting late"));
    picker.update(cx, |_, cx| {
        cx.emit(crate::app::picker::PickerEvent::Dismissed)
    });
    wait_for_api_condition(cx, |cx| clipboard_is(cx, "settled"));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("[late]".into()));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert_eq!(clipboard(cx).as_deref(), Some("late ok InvalidTarget"));
}

#[gpui::test]
fn a_slow_query_blocks_neither_later_queries_nor_selection(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) = start_live_input("transient.slow-query", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row "]);
    picker.update(cx, |picker, cx| picker.set_query("slow", cx));
    crate::test_support::settle(cx);
    picker.update(cx, |picker, cx| picker.set_query("ab", cx));
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["row ab"]);
    // The command resumes although the answer for "slow" never came.
    picker.update(cx, |picker, cx| picker.confirm(cx));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"ab","path":[]}"#)
    );
}

fn clipboard_is(cx: &gpui::App, expected: &str) -> bool {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .is_some_and(|text| text == expected)
}

#[gpui::test]
fn a_malformed_completion_answer_rejects_the_call(cx: &mut TestAppContext) {
    let (_host, _key, window, _window, completion) =
        start_live_input("transient.malformed-input", cx);
    let input = transient_input(&window, cx);
    crate::test_support::settle(cx);
    input.update(cx, |_, cx| {
        cx.emit(crate::app::transient::InputEvent::Dismissed)
    });
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    assert!(
        clipboard(cx)
            .as_deref()
            .is_some_and(|text| text.starts_with("caught "))
    );
}

#[gpui::test]
fn completion_match_follows_the_styles_setting_and_reports_utf16_ranges(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window) = live_window(cx);
    let run = |cx: &mut TestAppContext| {
        let pending = dispatch_product_command(&window, native_window, "transient.match", cx);
        assert_eq!(wait_for_command(pending, cx), CommandOutcome::Completed);
        clipboard(cx).unwrap()
    };
    // The default flex style matches "set" as a subsequence anywhere.
    let flex = run(cx);
    assert!(
        flex.contains(r#""index":0"#) && flex.contains(r#""index":2"#),
        "{flex}"
    );
    cx.update(|cx| {
        cx.default_global::<crate::app::settings::ApplicationSettings>()
            .0
            .set(
                crate::app::settings::COMPLETION_STYLES,
                serde_json::json!(["prefix"]),
                Default::default(),
            )
            .unwrap();
    });
    assert_eq!(run(cx), r#"[{"index":1,"ranges":[[0,3]]}]"#);
    cx.update(|cx| {
        cx.default_global::<crate::app::settings::ApplicationSettings>()
            .0
            .set(
                crate::app::settings::COMPLETION_STYLES,
                serde_json::json!(["substring"]),
                Default::default(),
            )
            .unwrap();
    });
    // "résetté" holds "set" after a two-byte letter: UTF-16 offsets, not bytes.
    assert_eq!(
        run(cx),
        r#"[{"index":1,"ranges":[[0,3]]},{"index":0,"ranges":[[1,4]]},{"index":2,"ranges":[[2,5]]}]"#
    );
}

#[gpui::test]
fn history_orders_recent_items_first_and_persists_in_package_storage(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window) = live_window(cx);
    let pending = dispatch_product_command(&window, native_window, "transient.history", cx);
    assert_eq!(wait_for_command(pending, cx), CommandOutcome::Completed);
    assert_eq!(clipboard(cx).as_deref(), Some("c,b|c,b,a,d"));
}

#[gpui::test]
fn tab_keys_switch_the_tab_a_queried_picker_asks_for(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.tabbed-query", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["all:"]);
    cx.simulate_keystrokes(native_window, "tab");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["files:"]);
    cx.simulate_input(native_window, "x");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["files:x"]);
    cx.simulate_keystrokes(native_window, "shift-tab shift-tab");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["actions:x"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"actions:x","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_queried_picker_starts_on_its_initial_tab(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.tabbed-initial", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["files:"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"files:","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn tab_keys_filter_the_items_of_a_local_picker_and_global_bindings_stay_blocked(
    cx: &mut TestAppContext,
) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.tabbed-items", cx);
    let picker = transient_picker(&window, cx);
    assert_eq!(
        cx.read(|cx| picker_labels(&picker, cx)),
        ["Anywhere", "File", "Action"]
    );
    // The strip lists every tab, and clicking one switches to it.
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    crate::test_support::settle(&mut visual);
    let actions = visual.debug_bounds("picker-tab-2").unwrap();
    visual.simulate_click(actions.center(), gpui::Modifiers::none());
    assert_eq!(
        picker.read_with(&visual, |picker, _| picker.visible_labels()),
        ["Anywhere", "Action"]
    );
    // Tab wraps from the last tab to the first, then moves on.
    cx.simulate_keystrokes(native_window, "tab tab");
    assert_eq!(
        cx.read(|cx| picker_labels(&picker, cx)),
        ["Anywhere", "File"]
    );
    // A global binding does not run while a picker with tabs has focus.
    cx.simulate_keystrokes(native_window, "cmd-n");
    crate::test_support::settle(cx);
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));
    cx.simulate_keystrokes(native_window, "down enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"f","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_sectioned_picker_groups_rows_inside_tabs_and_skips_headers(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.sectioned", cx);
    let picker = transient_picker(&window, cx);
    // Rows follow the sections' order; an untagged section goes first.
    assert_eq!(
        cx.read(|cx| picker_labels(&picker, cx)),
        ["Open file", "Open action", "Recent file"]
    );
    cx.simulate_keystrokes(native_window, "tab tab");
    assert_eq!(
        cx.read(|cx| picker_labels(&picker, cx)),
        ["Open file", "Open action"]
    );
    // The highlight moves over rows only, never onto a header.
    cx.simulate_keystrokes(native_window, "down enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some(r#"|{"kind":"selected","id":"a","path":[]}"#)
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

fn start_actions_picker(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::picker::Picker>,
    gpui::AnyWindowHandle,
    crate::app::CommandExecution,
) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.actions", cx);
    let picker = transient_picker(&window, cx);
    (picker, native_window, completion)
}

fn settled_with(expected: &str, cx: &mut TestAppContext) {
    wait_for_api_condition(cx, clipboard_has_outcome);
    assert_eq!(clipboard(cx).as_deref(), Some(expected));
}

#[gpui::test]
fn the_alternate_accept_key_settles_the_row_as_alternate(cx: &mut TestAppContext) {
    let (_picker, native_window, completion) = start_actions_picker(cx);
    cx.simulate_keystrokes(native_window, "down secondary-enter");
    settled_with(
        r#"|{"kind":"selected","id":"b","alternate":true,"path":[]}"#,
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn the_actions_list_replaces_the_rows_and_choosing_one_settles_the_picker(cx: &mut TestAppContext) {
    let (picker, native_window, completion) = start_actions_picker(cx);
    cx.simulate_keystrokes(native_window, "secondary-k");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["Open", "Rename"]);
    assert_eq!(cx.read(|cx| picker.read(cx).placeholder(cx)), "alpha");
    cx.simulate_keystrokes(native_window, "down enter");
    settled_with(
        r#"|{"kind":"action","id":"a","action":"rename","query":"","path":[]}"#,
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn going_back_from_the_actions_restores_the_rows_query_and_highlight(cx: &mut TestAppContext) {
    let (picker, native_window, _completion) = start_actions_picker(cx);
    cx.simulate_input(native_window, "a");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha", "beta"]);
    cx.simulate_keystrokes(native_window, "secondary-k");
    cx.simulate_input(native_window, "ren");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["Rename"]);
    // ← only goes back once the query is empty.
    cx.simulate_keystrokes(native_window, "left");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["Rename"]);
    cx.simulate_keystrokes(native_window, "end backspace backspace backspace left");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha", "beta"]);
    assert_eq!(cx.read(|cx| picker.read(cx).query(cx)), "a");
    cx.simulate_keystrokes(native_window, "secondary-k escape");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha", "beta"]);
    // Esc left the actions without dismissing the picker.
    cx.simulate_keystrokes(native_window, "escape");
    settled_with(r#"|{"kind":"dismissed"}"#, cx);
}

#[gpui::test]
fn right_shows_the_actions_only_with_the_caret_at_the_end_of_the_query(cx: &mut TestAppContext) {
    let (picker, native_window, _completion) = start_actions_picker(cx);
    cx.simulate_input(native_window, "al");
    cx.simulate_keystrokes(native_window, "left right");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha"]);
    cx.simulate_keystrokes(native_window, "left");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha"]);
    cx.simulate_keystrokes(native_window, "right right");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["Open", "Rename"]);
}

#[gpui::test]
fn a_row_without_actions_ignores_the_actions_keys(cx: &mut TestAppContext) {
    let (picker, native_window, _completion) = start_actions_picker(cx);
    cx.simulate_keystrokes(native_window, "down secondary-k right");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha", "beta"]);
}

#[gpui::test]
fn run_action_chooses_an_action_on_the_highlighted_row(cx: &mut TestAppContext) {
    let (_picker, native_window, completion) = start_actions_picker(cx);
    // beta offers no action, so the key does nothing there.
    cx.simulate_keystrokes(native_window, "down ctrl-r up ctrl-r");
    settled_with(
        r#"|{"kind":"action","id":"a","action":"rename","query":"","path":[]}"#,
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_binding_in_the_picker_view_switches_tabs(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, _completion) =
        start_live_input("transient.tabbed-rebound", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["all"]);
    cx.simulate_keystrokes(native_window, "ctrl-j");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["files"]);
}

#[gpui::test]
fn an_input_lists_matching_history_ahead_of_its_own_items(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    let (mut receiver, view) = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_input(
                    owner(None),
                    InputSpec::new("Search", "").prompt("/").history(vec![
                        "foo bar".into(),
                        "baz".into(),
                        "foo".into(),
                    ]),
                    None,
                    cx,
                )
            })
        })
        .unwrap()
        .unwrap();
    let view = view.upgrade().unwrap();
    let labels = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            view.read(cx)
                .items()
                .iter()
                .map(|item| item.label.clone())
                .collect::<Vec<_>>()
        })
    };
    // An empty field lists the whole history.
    assert_eq!(labels(cx), ["foo bar", "baz", "foo"]);

    cx.simulate_input(native_window, "fo");
    assert_eq!(labels(cx), ["foo bar", "foo"]);
    cx.simulate_keystrokes(native_window, "down tab");
    assert_eq!(cx.read(|cx| view.read(cx).text(cx)), "foo");

    // Enter submits the typed text, not the highlighted row.
    cx.simulate_input(native_window, "x");
    cx.simulate_keystrokes(native_window, "enter");
    assert_eq!(
        settle(&mut receiver, cx),
        TransientOutcome::Input("foox".into(), None)
    );
}

#[gpui::test]
fn tab_on_an_empty_input_accepts_its_placeholder_unless_a_row_is_highlighted(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    let open = |spec: InputSpec, cx: &mut TestAppContext| {
        let (receiver, view) = cx
            .update_window(native_window, |_, _, cx| {
                window.update(cx, |window, cx| {
                    window.begin_input(owner(None), spec, None, cx)
                })
            })
            .unwrap()
            .unwrap();
        (receiver, view.upgrade().unwrap())
    };
    let text =
        |view: &Entity<InputView>, cx: &mut TestAppContext| cx.read(|cx| view.read(cx).text(cx));

    // The empty field takes the placeholder; Enter then submits it.
    let (mut receiver, view) = open(InputSpec::new("Go", "").placeholder("12:3"), cx);
    cx.simulate_keystrokes(native_window, "tab");
    assert_eq!(text(&view, cx), "12:3");
    cx.simulate_keystrokes(native_window, "enter");
    assert_eq!(
        settle(&mut receiver, cx),
        TransientOutcome::Input("12:3".into(), None)
    );

    // A non-empty field ignores Tab.
    let (mut receiver, view) = open(InputSpec::new("Go", "7").placeholder("12:3"), cx);
    cx.simulate_keystrokes(native_window, "tab");
    assert_eq!(text(&view, cx), "7");
    cx.simulate_keystrokes(native_window, "escape");
    settle(&mut receiver, cx);

    // A highlighted history row wins over the placeholder.
    let spec = InputSpec::new("Go", "")
        .placeholder("12:3")
        .history(vec!["older".into()]);
    let (mut receiver, view) = open(spec, cx);
    cx.simulate_keystrokes(native_window, "tab");
    assert_eq!(text(&view, cx), "older");
    cx.simulate_keystrokes(native_window, "escape");
    settle(&mut receiver, cx);
}

#[gpui::test]
fn a_picker_starts_with_its_query_filtering_the_rows(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.initial-query", cx);
    let picker = transient_picker(&window, cx);
    assert_eq!(cx.read(|cx| picker.read(cx).query(cx)), "be");
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["beta"]);
    cx.simulate_keystrokes(native_window, "enter");
    settled_with(r#"|{"kind":"selected","id":"b","path":[]}"#, cx);
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_disabled_row_ignores_accepting_but_keeps_its_actions(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.disabled", cx);
    let picker = transient_picker(&window, cx);
    cx.simulate_keystrokes(native_window, "enter secondary-enter");
    assert!(cx.read(|cx| window.read(cx).transient.is_some()));
    assert_eq!(cx.read(|cx| picker_labels(&picker, cx)), ["alpha", "beta"]);
    cx.simulate_keystrokes(native_window, "secondary-k enter");
    settled_with(
        r#"|{"kind":"action","id":"a","action":"forget","query":"","path":[]}"#,
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_row_opens_nested_lists_and_back_restores_each_one(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) = start_live_input("transient.nested", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Repo", "Leaf"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Pull", "Branches"]);
    cx.simulate_keystrokes(native_window, "down enter");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["branch "]);
    cx.simulate_input(native_window, "x");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["branch x"]);
    // Esc climbs one level, to the highlight it left.
    cx.simulate_keystrokes(native_window, "escape");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Pull", "Branches"]);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.selected_entry(), Some(1));
        assert_eq!(picker.path(), ["repo"]);
    });
    // → on an opening row opens it again, under a fresh query.
    cx.simulate_keystrokes(native_window, "right");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["branch "]);
    cx.simulate_input(native_window, "y");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["branch y"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    let text = clipboard(cx).unwrap();
    let (highlights, result) = text.split_once('|').unwrap();
    // Highlights name the row, or null while a list waits for its rows, and
    // the path of its list, in order; changes made while a call runs collapse
    // into the latest, so any may be missing but the last.
    let mut expected = [
        "repo@",
        "pull@repo",
        "branches@repo",
        "null@repo/branches",
        "b:@repo/branches",
        "b:x@repo/branches",
        "branches@repo",
        "null@repo/branches",
        "b:@repo/branches",
        "b:y@repo/branches",
    ]
    .into_iter();
    for highlight in highlights.split(',') {
        assert!(expected.any(|e| e == highlight), "{text}");
    }
    assert!(highlights.ends_with("b:y@repo/branches"), "{text}");
    assert_eq!(
        result,
        r#"{"kind":"selected","id":"b:y","path":["repo","branches"]}"#
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

fn shown_picker(
    window: &Entity<KnotWindow>,
    cx: &gpui::App,
) -> Option<Entity<crate::app::picker::Picker>> {
    window
        .read(cx)
        .transient
        .as_ref()
        .and_then(|active| active.picker())
        .cloned()
}

fn clipboard_has(entry: &'static str) -> impl Fn(&gpui::App) -> bool {
    move |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|text| text.contains(entry))
    }
}

#[gpui::test]
fn a_command_row_shows_the_commands_picker_in_place_and_back_returns(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) =
        start_live_input("transient.command-row", cx);
    let top = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| {
        picker_labels(&top, cx) == ["Alpha", "Child", "None"]
    });
    assert!(
        clipboard(cx)
            .unwrap()
            .contains("opens transient.child-nothing,transient.child-picker")
    );
    cx.simulate_keystrokes(native_window, "down enter");
    wait_for_api_condition(cx, |cx| {
        shown_picker(&window, cx).is_some_and(|shown| shown != top)
    });
    let child = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&child, cx) == ["C1", "C2"]);
    child.read_with(cx, |picker, _| assert_eq!(picker.trail(), ["Top", "Child"]));
    // ← on the empty query returns to the list below, its highlight kept.
    cx.simulate_keystrokes(native_window, "left");
    wait_for_api_condition(cx, clipboard_has(r#"child {"kind":"dismissed"}"#));
    assert_eq!(transient_picker(&window, cx), top);
    top.read_with(cx, |picker, _| {
        assert_eq!(picker.selected_entry(), Some(1));
        assert!(!picker.is_opening());
    });
    // Choosing in the command's picker closes both.
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, |cx| {
        shown_picker(&window, cx)
            .is_some_and(|shown| shown != top && picker_labels(&shown, cx) == ["C1", "C2"])
    });
    cx.simulate_keystrokes(native_window, "down enter");
    wait_for_api_condition(cx, clipboard_has(r#"top {"kind":"dismissed"}"#));
    wait_for_api_condition(
        cx,
        clipboard_has(r#"child {"kind":"selected","id":"c2","path":[]}"#),
    );
    assert!(cx.read(|cx| window.read(cx).transient.is_none()));
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_command_row_whose_command_shows_no_picker_leaves_the_picker(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, _completion) =
        start_live_input("transient.command-row", cx);
    let top = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| {
        picker_labels(&top, cx) == ["Alpha", "Child", "None"]
    });
    cx.simulate_keystrokes(native_window, "down down enter");
    wait_for_api_condition(cx, clipboard_has("nothing ran"));
    let text = clipboard(cx).unwrap();
    assert!(
        text.find("accepted none@").unwrap() < text.find("nothing ran").unwrap(),
        "{text}"
    );
    wait_for_api_condition(cx, |cx| !top.read(cx).is_opening());
    assert_eq!(transient_picker(&window, cx), top);
    // The field takes keys again.
    cx.simulate_input(native_window, "al");
    wait_for_api_condition(cx, |cx| top.read(cx).query(cx) == "al");
}

#[gpui::test]
fn an_action_chosen_inside_a_nested_list_reports_its_path(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) = start_live_input("transient.nested", cx);
    let picker = transient_picker(&window, cx);
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Repo", "Leaf"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Pull", "Branches"]);
    cx.simulate_keystrokes(native_window, "down secondary-k");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Drop"]);
    cx.simulate_keystrokes(native_window, "enter");
    wait_for_api_condition(cx, clipboard_has_outcome);
    let text = clipboard(cx).unwrap();
    assert!(
        text.ends_with(
            r#"|{"kind":"action","id":"branches","action":"drop","query":"","path":["repo"]}"#
        ),
        "{text}"
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn a_deep_initial_path_shows_the_list_and_back_climbs(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window, completion) = start_live_input("transient.deep", cx);
    let picker = transient_picker(&window, cx);
    // The query filters the deepest list.
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["qux"]);
    picker.read_with(cx, |picker, _| {
        assert_eq!(picker.path(), ["repo", "branches"]);
        assert_eq!(picker.title(), Some("Branches"));
    });
    cx.simulate_keystrokes(native_window, "backspace");
    cx.simulate_keystrokes(native_window, "left");
    wait_for_api_condition(cx, |cx| picker_labels(&picker, cx) == ["Branches"]);
    cx.simulate_keystrokes(native_window, "escape escape");
    wait_for_api_condition(cx, clipboard_has_outcome);
    settled_with(r#"|{"kind":"dismissed"}"#, cx);
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn an_opening_row_without_on_open_is_rejected(cx: &mut TestAppContext) {
    let (_host, _key, window, native_window) = live_window(cx);
    let pending = dispatch_product_command(
        &window,
        native_window,
        "transient.opens-without-handler",
        cx,
    );
    assert_eq!(wait_for_command(pending, cx), CommandOutcome::Completed);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some("|picker items that open require onOpen")
    );
}

#[gpui::test]
fn long_picker_lists_have_a_scrollbar_the_pointer_drags(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    let items = (0..40)
        .map(|n| PickerItem {
            id: format!("{n}"),
            label: format!("Item {n}"),
            section: Some("all".into()),
            ..picker_items().remove(0)
        })
        .collect();
    let _receiver = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_picker(owner(None), "Pick".into(), items, None, cx)
            })
        })
        .unwrap()
        .unwrap();
    let picker = transient_picker(&window, cx);
    let handle = |cx: &TestAppContext| cx.read(|cx| picker.read(cx).scroll_handle());
    let assert_row_clears_the_bar = |cx: &mut TestAppContext| {
        let row = gpui::VisualTestContext::from_window(native_window, cx)
            .debug_bounds("picker-row-0")
            .unwrap();
        assert!(row.right() < handle(cx).bounds().right() - px(10.));
    };
    crate::app::scrollbar::assert_drags(native_window, &handle(cx), cx);
    assert_row_clears_the_bar(cx);

    // A sectioned picker scrolls a plain column.
    picker.update(cx, |picker, cx| {
        picker.set_sections(
            vec![crate::app::picker::PickerSection {
                id: "all".into(),
                label: Some("All".into()),
            }],
            cx,
        )
    });
    crate::app::scrollbar::assert_drags(native_window, &handle(cx), cx);
    assert_row_clears_the_bar(cx);
    // Dragging chose no row.
    cx.read(|cx| assert!(window.read(cx).transient.is_some()));
}

#[gpui::test]
fn a_long_completion_list_has_a_scrollbar_the_pointer_drags(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (window, native_window) = empty_product_window(&documents, cx);
    let history = (0..20).map(|n| format!("entry {n}")).collect();
    let _pending = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.begin_input(
                    owner(None),
                    InputSpec::new("Search", "").history(history),
                    None,
                    cx,
                )
            })
        })
        .unwrap()
        .unwrap();
    let input = transient_input(&window, cx);
    let handle = cx.read(|cx| input.read(cx).scroll_handle());
    crate::app::scrollbar::assert_drags(native_window, &handle, cx);
    // Dragging accepted no row.
    assert_eq!(cx.read(|cx| field_text(&input, cx)), "");
}
