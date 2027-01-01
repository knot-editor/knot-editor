//! A file's editor reopens where its last editor left off.
use super::*;
use crate::app::commands::dispatch::REOPEN_CLOSED_TAB_COMMAND;
use crate::app::editor::EditorViewState;
use crate::app::view_state_memory::{recall, remember};
use crate::test_support::settle;

const FILE: &str = "mem://product/notes.txt";
const OTHER: &str = "mem://product/other.txt";

fn state(caret: usize, top: usize, folds: Vec<std::ops::Range<usize>>) -> EditorViewState {
    EditorViewState {
        anchor: caret,
        caret,
        top,
        scroll_x: 0.,
        folds,
    }
}

/// A window showing an untitled document, over files of twenty lines.
fn window(cx: &mut TestAppContext) -> Entity<KnotWindow> {
    let documents = install_globals(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    let text = (0..20)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    for uri in [FILE, OTHER] {
        provider
            .seed_file(ResourceUri::parse(uri).unwrap(), text.as_bytes())
            .unwrap();
    }
    cx.set_global(ApplicationFileSystems(filesystems));
    let untitled = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(untitled).unwrap().model().clone());
    headless_window(untitled, model, cx)
}

/// Open `uri` in `window`'s focused pane as Open does.
fn open(window: &Entity<KnotWindow>, uri: &str, cx: &mut TestAppContext) {
    let target = cx.read(|cx| current_open_target(window, cx));
    let mut opened = window.update(cx, |window, cx| {
        window.start_open_operation(
            OpenRequest::from_uri_for_product(ResourceUri::parse(uri).unwrap()),
            target,
            false,
            cx,
        )
    });
    settle(cx);
    assert!(opened.try_recv().unwrap().is_ok());
}

fn focused_editor(
    window: &Entity<KnotWindow>,
    cx: &TestAppContext,
) -> Entity<crate::app::editor::Editor> {
    cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .unwrap()
            .read(cx)
            .editor()
            .clone()
    })
}

fn view_state(window: &Entity<KnotWindow>, cx: &TestAppContext) -> EditorViewState {
    let editor = focused_editor(window, cx);
    cx.read(|cx| editor.read(cx).view_state(cx))
}

fn set_view_state(window: &Entity<KnotWindow>, state: EditorViewState, cx: &mut TestAppContext) {
    let editor = focused_editor(window, cx);
    editor.update(cx, |editor, cx| editor.restore_view_state(state, cx));
}

fn run(window: &Entity<KnotWindow>, name: &'static str, cx: &mut TestAppContext) {
    let execution = dispatch_product_command(window, Headless, name, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
}

fn recalled(uri: &str, cx: &TestAppContext) -> Option<EditorViewState> {
    cx.read(|cx| recall(uri, cx))
}

fn set_restore(on: bool, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<crate::app::settings::ApplicationSettings>()
            .0
            .set(
                crate::app::settings::WORKBENCH_RESTORE_VIEW_STATE.key(),
                on.into(),
                crate::app::settings::SettingsScope::default(),
            )
            .unwrap()
    });
}

#[gpui::test]
fn a_closed_file_reopens_with_its_caret_scroll_and_folds(cx: &mut TestAppContext) {
    let window = window(cx);
    open(&window, FILE, cx);
    // Line 12 sits under a fold of lines 3 to 5 and the view's top at line 8.
    let fold = 21..41;
    let left = state(90, 56, vec![fold]);
    set_view_state(&window, left.clone(), cx);
    assert_eq!(view_state(&window, cx), left);
    run(&window, CLOSE_TAB_COMMAND, cx);
    assert_eq!(recalled(FILE, cx), Some(left.clone()));

    open(&window, FILE, cx);
    assert_eq!(view_state(&window, cx), left);
    // A file with nothing recorded opens at its start.
    open(&window, OTHER, cx);
    assert_eq!(view_state(&window, cx), EditorViewState::default());
}

#[gpui::test]
fn another_window_opens_a_file_at_its_recorded_state_not_the_live_one(cx: &mut TestAppContext) {
    let first = window(cx);
    open(&first, FILE, cx);
    let recorded = state(14, 0, Vec::new());
    set_view_state(&first, recorded.clone(), cx);
    run(&first, CLOSE_TAB_COMMAND, cx);
    open(&first, FILE, cx);
    set_view_state(&first, state(70, 0, Vec::new()), cx);

    let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
    let untitled = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(untitled).unwrap().model().clone());
    let second = headless_window(untitled, model, cx);
    open(&second, FILE, cx);
    assert_eq!(view_state(&second, cx), recorded);
}

#[gpui::test]
fn closing_a_window_and_quitting_record_their_editors(cx: &mut TestAppContext) {
    let first = window(cx);
    let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
    let untitled = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(untitled).unwrap().model().clone());
    let second = headless_window(untitled, model, cx);
    open(&second, OTHER, cx);
    let closed = state(28, 0, Vec::new());
    set_view_state(&second, closed.clone(), cx);
    run(&second, CLOSE_WINDOW_COMMAND, cx);
    assert_eq!(recalled(OTHER, cx), Some(closed));

    open(&first, FILE, cx);
    let quit = state(42, 0, Vec::new());
    set_view_state(&first, quit.clone(), cx);
    run(&first, QUIT_COMMAND, cx);
    assert_eq!(recalled(FILE, cx), Some(quit));
}

#[gpui::test]
fn a_position_set_after_opening_wins_over_the_recorded_one(cx: &mut TestAppContext) {
    let window = window(cx);
    cx.update(|cx| remember(FILE, state(14, 0, Vec::new()), cx));
    open(&window, FILE, cx);
    // As go to definition or a search result does once the file is open.
    let target = state(63, 0, Vec::new());
    set_view_state(&window, target.clone(), cx);
    assert_eq!(view_state(&window, cx), target);
}

#[gpui::test]
fn with_the_setting_off_nothing_is_recorded_or_applied(cx: &mut TestAppContext) {
    let window = window(cx);
    let kept = state(14, 0, Vec::new());
    cx.update(|cx| remember(FILE, kept.clone(), cx));
    set_restore(false, cx);
    open(&window, FILE, cx);
    assert_eq!(view_state(&window, cx), EditorViewState::default());
    set_view_state(&window, state(63, 0, Vec::new()), cx);
    run(&window, CLOSE_TAB_COMMAND, cx);
    assert_eq!(recalled(FILE, cx), Some(kept.clone()));

    set_restore(true, cx);
    open(&window, FILE, cx);
    assert_eq!(view_state(&window, cx), kept);
}

#[gpui::test]
fn reopen_closed_tab_keeps_its_own_state(cx: &mut TestAppContext) {
    let window = window(cx);
    open(&window, FILE, cx);
    let closed = state(63, 0, Vec::new());
    set_view_state(&window, closed.clone(), cx);
    run(&window, CLOSE_TAB_COMMAND, cx);
    cx.update(|cx| remember(FILE, state(14, 0, Vec::new()), cx));
    run(&window, REOPEN_CLOSED_TAB_COMMAND, cx);
    assert_eq!(view_state(&window, cx), closed);
}
