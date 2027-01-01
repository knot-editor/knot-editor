use super::super::launch::open_tab_transfer_window;
use super::super::{
    ApplicationProtectedClosure, ApplicationTerminalSessions, ApplicationWindows, KnotWindow,
    create_untitled_document,
};
use super::{TabRelocationDestination, TabRelocationSource};
use crate::app::documents::DocumentDirty;
use crate::app::{
    product::tests::{install_globals, product_window},
    workbench::{SplitEdge, TabMoveDestination, TabMovePlacement, TabSurfaceId},
};
use crate::test_support::settle;
use gpui::{App, AppContext, Entity, Focusable, TestAppContext};
use knot_protocol::CommandOutcome;
use std::sync::Arc;

fn capture(window: &Entity<KnotWindow>, cx: &App) -> TabRelocationSource {
    let window = window.read(cx);
    let workbench = window.workbench.read(cx);
    let pane = workbench.focused_pane().unwrap();
    window
        .capture_tab_relocation(pane.id(), pane.active_tab_id(), cx)
        .unwrap()
}

fn target(
    window: &Entity<KnotWindow>,
    placement: TabMovePlacement,
    cx: &App,
) -> TabRelocationDestination {
    let source = capture(window, cx);
    TabRelocationDestination {
        window: window.downgrade(),
        workbench: source.workbench,
        tab: TabMoveDestination::At {
            anchor: source.tab,
            placement,
        },
    }
}

#[gpui::test]
async fn dirty_last_document_view_moves_to_new_window_without_closure(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let text = format!("first\nsecond\nthird\n{}", "line\n".repeat(200));
    model.update(cx, |model, _| model.replace(0..0, &text).unwrap());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let (origin, command, editor) = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.focus_active_surface(cx);
                let command = window.capture_command_target(cx);
                let editor = window.workbench.read(cx).focused_editor().unwrap().clone();
                editor.update(cx, |editor, cx| {
                    editor.editor().clone().update(cx, |editor, cx| {
                        editor.restore_view_state(
                            crate::app::editor::EditorViewState {
                                anchor: 1,
                                caret: 8,
                                top: 6,
                                scroll_x: 12.,
                                folds: Vec::new(),
                            },
                            cx,
                        )
                    })
                });
                (
                    window
                        .capture_tab_relocation(
                            command.tab.unwrap().pane,
                            command.tab.unwrap().tab,
                            cx,
                        )
                        .unwrap(),
                    command,
                    editor,
                )
            })
        })
        .unwrap();
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to_new_window_with(&origin, cx, open_tab_transfer_window)
            })
        })
        .unwrap()
        .await;
    assert_eq!(outcome, CommandOutcome::Completed);
    let destination_window = *cx
        .windows()
        .iter()
        .find(|window| **window != source_window)
        .unwrap();
    let destination = cx
        .update_window(destination_window, |_, native_window, _| {
            native_window.root::<KnotWindow>().flatten().unwrap()
        })
        .unwrap();
    cx.read(|cx| {
        let workbench = destination.read(cx).workbench.read(cx);
        let moved = workbench.focused_pane().unwrap().active_tab();
        assert_eq!(moved.document_id(), Some(document));
        assert_eq!(workbench.editor(moved), Some(&editor));
        assert_eq!(
            editor.read(cx).editor().read(cx).view_state(cx),
            crate::app::editor::EditorViewState {
                anchor: 1,
                caret: 8,
                top: 6,
                scroll_x: 12.,
                folds: Vec::new(),
            }
        );
        assert_eq!(
            cx.global::<ApplicationWindows>().view_count(document, cx),
            1
        );
        assert!(documents.read(cx).get(document).unwrap().is_dirty(cx));
        assert_eq!(model.read(cx).text(), text);
        assert!(!*cx.global::<ApplicationProtectedClosure>().0.borrow());
        assert_eq!(command.validate_tab(cx), Err(CommandOutcome::InvalidTarget));
        // The source window is left with an empty center.
        let source = source.read(cx).workbench.read(cx);
        assert_eq!(source.center(), None);
        assert_eq!(source.focused_pane_id(), None);
    });
    cx.update_window(destination_window, |_, native_window, cx| {
        assert!(editor.focus_handle(cx).is_focused(native_window))
    })
    .unwrap();
}

#[gpui::test]
fn relocation_into_existing_document_pane_keeps_application_view_counts(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let (destination, _) = product_window(document, model, cx);
    let origin = cx.read(|cx| capture(&source, cx));
    let target = cx.read(|cx| target(&destination, TabMovePlacement::Before, cx));
    let original = cx.read(|cx| {
        source
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .unwrap()
            .clone()
    });
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to(&origin, &target, cx)
            })
        })
        .unwrap();
    assert_eq!(outcome, CommandOutcome::Completed);
    cx.read(|cx| {
        assert_eq!(
            cx.global::<ApplicationWindows>().view_count(document, cx),
            2
        );
        let workbench = destination.read(cx).workbench.read(cx);
        let pane = workbench.focused_pane().unwrap();
        assert_eq!(workbench.editor(&pane.tabs()[0]), Some(&original));
        assert_eq!(pane.active_tab_id(), pane.tabs()[0].id());
        assert_eq!(pane.tabs().len(), 2);
    });
}

#[gpui::test]
fn abandoning_an_inactive_tab_capture_keeps_focus_and_document_ownership(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| model.replace(0..0, "unsaved").unwrap());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let (destination, _) = product_window(document, model.clone(), cx);
    let inactive = cx.read(|cx| capture(&source, cx));
    source.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, cx| {
            workbench
                .open_tab_for_document(inactive.tab.tab.pane_id, document, model, cx)
                .unwrap();
        })
    });
    let (before, active) = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.focus_active_surface(cx);
                (
                    window.workbench.read(cx).tab_snapshots(),
                    window
                        .workbench
                        .read(cx)
                        .focused_pane()
                        .unwrap()
                        .active_tab_id(),
                )
            })
        })
        .unwrap();
    let attempt = cx.read(|cx| {
        (
            source
                .read(cx)
                .capture_tab_relocation(inactive.tab.tab.pane_id, inactive.tab.tab.tab_id, cx)
                .unwrap(),
            target(&destination, TabMovePlacement::End, cx),
        )
    });
    drop(attempt);
    settle(cx);
    cx.read(|cx| {
        let workbench = source.read(cx).workbench.read(cx);
        assert_eq!(workbench.tab_snapshots(), before);
        assert_eq!(workbench.focused_pane().unwrap().active_tab_id(), active);
        assert_eq!(
            cx.global::<ApplicationWindows>().view_count(document, cx),
            3
        );
        assert!(documents.read(cx).get(document).unwrap().is_dirty(cx));
        assert!(!*cx.global::<ApplicationProtectedClosure>().0.borrow());
        assert_eq!(cx.windows().len(), 2);
    });
}

#[gpui::test]
async fn failed_creation_and_stale_or_closed_destination_leave_source_intact(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let (destination, destination_window) = product_window(document, model.clone(), cx);
    let origin = cx.read(|cx| capture(&source, cx));
    let target = cx.read(|cx| target(&destination, TabMovePlacement::End, cx));
    let before = cx.read(|cx| source.read(cx).workbench.read(cx).tab_snapshots());
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to_new_window_with(&origin, cx, |_| {
                    gpui::Task::ready(Err(anyhow::anyhow!("creation failed")))
                })
            })
        })
        .unwrap()
        .await;
    assert!(matches!(outcome, CommandOutcome::HandlerFailure { .. }));
    destination.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, cx| {
            let pane = workbench.focused_pane().unwrap();
            workbench.replace_tab_document(pane.id(), pane.active_tab_id(), document, model, cx)
        })
    });
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to(&origin, &target, cx)
            })
        })
        .unwrap();
    assert_eq!(outcome, CommandOutcome::InvalidTarget);
    let target = cx.read(|cx| self::target(&destination, TabMovePlacement::End, cx));
    cx.update_window(destination_window, |_, native_window, _| {
        native_window.remove_window()
    })
    .unwrap();
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to(&origin, &target, cx)
            })
        })
        .unwrap();
    assert_eq!(outcome, CommandOutcome::InvalidTarget);
    cx.read(|cx| {
        assert_eq!(source.read(cx).workbench.read(cx).tab_snapshots(), before);
        assert!(source.read(cx).relocation_is_live(&origin, cx));
    });
}

#[gpui::test]
async fn source_replaced_during_window_creation_rejects_move_and_cleans_destination(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let origin = cx.read(|cx| capture(&source, cx));
    let workbench = cx.read(|cx| source.read(cx).workbench.clone());
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to_new_window_with(&origin, cx, |cx| {
                    let destination = open_tab_transfer_window(cx);
                    workbench.update(cx, |workbench, cx| {
                        workbench.replace_tab_document(
                            origin.tab.tab.pane_id,
                            origin.tab.tab.tab_id,
                            document,
                            model,
                            cx,
                        )
                    });
                    destination
                })
            })
        })
        .unwrap()
        .await;
    assert_eq!(outcome, CommandOutcome::InvalidTarget);
    assert!(cx.windows() == vec![source_window]);
    cx.read(|cx| assert_eq!(source.read(cx).workbench.read(cx).view_count(document), 1));
}

#[gpui::test]
fn terminal_moves_within_window_then_hands_off_into_existing_window(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let (destination, _) = product_window(document, model, cx);
    cx.update_window(source_window, |_, _, cx| {
        source.update(cx, |window, cx| {
            let pane = window.workbench.read(cx).focused_pane_id().unwrap();
            assert!(
                window
                    .new_terminal_in_pane(
                        Some(pane),
                        &crate::app::product::operations::TerminalLocation::Center,
                        None,
                        cx
                    )
                    .is_some()
            );
        })
    })
    .unwrap();
    source.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, cx| {
            let pane = workbench.focused_pane().unwrap();
            let pane_id = pane.id();
            let document_tab = pane
                .tabs()
                .iter()
                .find(|tab| tab.document_id() == Some(document))
                .unwrap()
                .id();
            workbench
                .request_close_tab(pane_id, document_tab, document, false, 2, cx)
                .unwrap();
        })
    });
    let origin = cx.read(|cx| capture(&source, cx));
    let same_window = cx.read(|cx| target(&source, TabMovePlacement::Split(SplitEdge::Right), cx));
    let source_view = cx.read(|cx| {
        source
            .read(cx)
            .workbench
            .read(cx)
            .focused_terminal_view()
            .unwrap()
            .clone()
    });
    let TabSurfaceId::Terminal(id) = origin.tab.tab.surface else {
        panic!("expected terminal");
    };
    let session = cx.read(|cx| {
        cx.global::<ApplicationTerminalSessions>()
            .0
            .borrow()
            .sessions[&id]
            .clone()
    });
    let grid = cx.read(|cx| session.read(cx).terminal().unwrap().clone());
    assert_eq!(
        cx.update_window(source_window, |_, _, cx| source.update(cx, |window, cx| {
            window.relocate_tab_to(&origin, &same_window, cx)
        }))
        .unwrap(),
        CommandOutcome::Completed
    );
    cx.read(|cx| {
        assert_eq!(
            source.read(cx).workbench.read(cx).focused_terminal_view(),
            Some(&source_view)
        );
        assert!(source_view.read(cx).is_attached_to(&session));
        assert!(!source.read(cx).relocation_is_live(&origin, cx));
    });
    let origin = cx.read(|cx| capture(&source, cx));
    let target = cx.read(|cx| target(&destination, TabMovePlacement::End, cx));
    assert_eq!(
        cx.update_window(source_window, |_, _, cx| source
            .update(cx, |window, cx| window
                .relocate_tab_to(&origin, &target, cx)))
            .unwrap(),
        CommandOutcome::Completed
    );
    let moved_view = cx.read(|cx| {
        destination
            .read(cx)
            .workbench
            .read(cx)
            .focused_terminal_view()
            .unwrap()
            .clone()
    });
    cx.read(|cx| {
        assert_ne!(source_view, moved_view);
        assert!(!source_view.read(cx).is_attached_to(&session));
        assert!(moved_view.read(cx).is_attached_to(&session));
        assert_eq!(
            session.read(cx).status(),
            crate::app::terminal::session::TerminalStatus::Running
        );
        assert!(Arc::ptr_eq(session.read(cx).terminal().unwrap(), &grid));
        assert_eq!(
            cx.global::<ApplicationTerminalSessions>()
                .0
                .borrow()
                .sessions[&id],
            session
        );
        assert!(source.read(cx).workbench.read(cx).panes().is_empty());
        assert_eq!(
            cx.global::<ApplicationWindows>().view_count(document, cx),
            1
        );
    });
    let size = knot_terminal::TerminalSize {
        columns: 80,
        rows: 20,
        cell_width: 9,
        cell_height: 18,
    };
    moved_view.update(cx, |view, cx| view.resize(size, cx));
    let stale_size = knot_terminal::TerminalSize {
        columns: 40,
        rows: 10,
        cell_width: 9,
        cell_height: 18,
    };
    source_view.update(cx, |view, cx| view.resize(stale_size, cx));
    cx.read(|cx| assert_eq!(session.read(cx).size(), size));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
async fn tool_tear_out_and_cross_window_transfer_cancel_without_new_window(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (source, source_window) = product_window(document, model.clone(), cx);
    let (destination, _) = product_window(document, model, cx);
    source.update(cx, |window, cx| {
        window.ensure_test_tool(false, cx);
        cx.notify();
    });
    settle(cx);
    let before = cx.read(|cx| source.read(cx).workbench.read(cx).tab_snapshots());
    let tool = cx.read(|cx| {
        let window = source.read(cx);
        let workbench = window.workbench.read(cx);
        let explorer = window.test_tool_frame(cx).unwrap();
        let (tool_pane, tool_tab) = workbench.tool_tab(explorer).unwrap();
        window
            .capture_tab_relocation(tool_pane, tool_tab, cx)
            .unwrap()
    });
    assert!(matches!(tool.tab.tab.surface, TabSurfaceId::Tool(_)));
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| {
                window.relocate_tab_to_new_window_with(&tool, cx, |_| {
                    panic!("tool tear-out must not create a window")
                })
            })
        })
        .unwrap()
        .await;
    assert_eq!(outcome, CommandOutcome::Unavailable);
    let target = cx.read(|cx| target(&destination, TabMovePlacement::End, cx));
    let outcome = cx
        .update_window(source_window, |_, _, cx| {
            source.update(cx, |window, cx| window.relocate_tab_to(&tool, &target, cx))
        })
        .unwrap();
    assert_eq!(outcome, CommandOutcome::Unavailable);
    cx.read(|cx| {
        assert_eq!(cx.windows().len(), 2);
        assert_eq!(source.read(cx).workbench.read(cx).tab_snapshots(), before);
        assert!(source.read(cx).relocation_is_live(&tool, cx));
    });
}
