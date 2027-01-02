use super::*;
use crate::keys::Keystroke;
use knot_protocol::ExtensionLifecycleId;
use knot_protocol::{
    CommandArgumentValue, ExtensionId, ExtensionKey, TreeChildrenPage, TreeGroupStyle,
    TreeProviderError,
};

const OWNER: TreeProviderIdentity = TreeProviderIdentity {
    owner: ExtensionKey::new(ExtensionId::new(7), ExtensionLifecycleId::new(2)),
    registration: TreeProviderRegistrationId::new(3),
};

fn item(id: &str) -> TreeItem {
    TreeItem {
        id: id.into(),
        label: id.into(),
        description: None,
        tooltip: None,
        detail: None,
        detail_max_lines: None,
        bold: false,
        header: false,
        loading: false,
        icon: None,
        collapsible_state: TreeCollapsibleState::None,
        command: None,
        arguments: CommandArgumentValue::Null,
        kind: TreeItemKind::Item,
        selectable: true,
        muted: false,
        status_text: None,
        keys: None,
        icon_color: None,
        badge: None,
        actions: Vec::new(),
        draggable: false,
        drop_target: false,
        resource: None,
        pills: Vec::new(),
        graph: None,
        cells: Vec::new(),
        decoration: None,
        decoration_color: Default::default(),
        group_style: Default::default(),
    }
}

fn folder(id: &str) -> TreeItem {
    TreeItem {
        collapsible_state: TreeCollapsibleState::Collapsed,
        ..item(id)
    }
}

fn group(id: &str) -> TreeItem {
    TreeItem {
        kind: TreeItemKind::Group,
        ..item(id)
    }
}

fn items(range: std::ops::Range<usize>) -> Vec<TreeItem> {
    range.map(|n| item(&format!("r{n}"))).collect()
}

fn some(id: &str) -> Option<String> {
    Some(id.to_owned())
}

/// A tree with a provider, whose root is loading.
fn tree() -> TreeState {
    let mut tree = TreeState::new("outline".into(), "1".into(), ViewId::new(9));
    tree.register_provider("outline", OWNER).unwrap();
    tree
}

fn response(
    parent: Option<&str>,
    generation: u64,
    result: Result<TreeChildrenPage, TreeProviderError>,
) -> TreeChildrenResponse {
    TreeChildrenResponse {
        registration: OWNER.registration,
        window: "1".into(),
        view: ViewId::new(9),
        parent_id: parent.map(str::to_owned),
        generation,
        result,
    }
}

/// Answer the latest request for the children of `parent`.
fn answer_page(
    tree: &mut TreeState,
    parent: Option<&str>,
    items: Vec<TreeItem>,
    more: bool,
) -> Vec<TreeEffect> {
    let page = TreeChildrenPage { items, more };
    tree.apply_response(response(parent, tree.generation(parent), Ok(page)))
        .expect("the answer is current")
}

fn answer(tree: &mut TreeState, parent: Option<&str>, items: Vec<TreeItem>) -> Vec<TreeEffect> {
    answer_page(tree, parent, items, false)
}

fn fail(tree: &mut TreeState, parent: Option<&str>, message: &str) {
    let error = TreeProviderError {
        message: message.into(),
    };
    tree.apply_response(response(parent, tree.generation(parent), Err(error)))
        .expect("the answer is current");
}

fn refresh(tree: &mut TreeState) -> TreeEffect {
    tree.invalidate(OWNER.registration, None).unwrap()
}

fn labels(tree: &TreeState) -> Vec<String> {
    tree.rows()
        .items()
        .map(|(_, item)| item.label.text.clone())
        .collect()
}

/// The requests among `effects`, as `(parent, after, count)`.
fn requests<'a>(
    effects: impl IntoIterator<Item = &'a TreeEffect>,
) -> Vec<(Option<String>, Option<String>, usize)> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            TreeEffect::RequestChildren { request, .. } => Some((
                request.parent_id.clone(),
                request.after.clone(),
                request.count,
            )),
            _ => None,
        })
        .collect()
}

fn selection(id: Option<&str>) -> TreeEffect {
    TreeEffect::SelectionChanged {
        provider: OWNER,
        selection: TreeSelection {
            lead: id.map(str::to_owned),
            ids: id.map(str::to_owned).into_iter().collect(),
        },
    }
}

fn reveal(tree: &mut TreeState, path: &[&str]) -> Vec<TreeEffect> {
    tree.reveal(path.iter().map(|id| (*id).to_owned()).collect())
}

#[test]
fn provider_registration_enforces_view_and_ownership() {
    let mut tree = TreeState::new("outline".into(), "1".into(), ViewId::new(9));
    tree.set_member(some("left"));
    assert_eq!(
        tree.register_provider("wrong-view", OWNER),
        Err(TreeRegistrationError::WrongView)
    );
    let Ok(TreeEffect::RequestChildren { provider, request }) =
        tree.register_provider("outline", OWNER)
    else {
        panic!("a new provider is asked for the root");
    };
    assert_eq!(provider, OWNER);
    assert_eq!(
        request,
        TreeChildrenRequest {
            registration: OWNER.registration,
            window: "1".into(),
            view: ViewId::new(9),
            key: some("left"),
            parent_id: None,
            after: None,
            count: 0,
            generation: tree.generation(None),
        }
    );
    let other = TreeProviderIdentity {
        registration: TreeProviderRegistrationId::new(4),
        ..OWNER
    };
    assert_eq!(
        tree.register_provider("outline", other),
        Err(TreeRegistrationError::ProviderInUse)
    );
    let missing = Err(TreeRegistrationError::ProviderNotFound);
    assert_eq!(tree.unregister_provider(other.registration), missing);
    assert!(tree.invalidate(other.registration, None).is_err());
    assert!(!tree.remove_lifecycle(ExtensionKey::new(
        OWNER.owner.extension,
        ExtensionLifecycleId::new(1)
    )));
    assert_eq!(tree.provider(), Some(OWNER));
}

#[test]
fn stale_and_misdirected_answers_are_dropped() {
    let mut tree = tree();
    let stale = tree.generation(None);
    refresh(&mut tree);
    let empty = |generation| response(None, generation, Ok(Default::default()));
    assert_eq!(tree.apply_response(empty(stale)), None);
    let current = tree.generation(None);
    let mut elsewhere = empty(current);
    elsewhere.window = "2".into();
    assert_eq!(tree.apply_response(elsewhere), None);
    let mut elsewhere = empty(current);
    elsewhere.view = ViewId::new(10);
    assert_eq!(tree.apply_response(elsewhere), None);
    assert!(tree.is_loading());

    answer(&mut tree, None, vec![item("root")]);
    assert_eq!(labels(&tree), ["root"]);
}

#[test]
fn a_provider_takes_what_it_loaded_with_it() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a")]);
    tree.expand("a");
    tree.select(some("a"));
    let generation = tree.generation(None);
    tree.unregister_provider(OWNER.registration).unwrap();
    let late = response(None, generation, Ok(Default::default()));
    assert_eq!(tree.apply_response(late), None);
    assert_eq!(tree.parent_counts(), (0, 0));
    assert_eq!(tree.lead(), None);
    assert!(!tree.is_expanded("a"));
    assert!(tree.rows().is_empty());

    tree.register_provider("outline", OWNER).unwrap();
    let generation = tree.generation(None);
    assert!(tree.remove_lifecycle(OWNER.owner));
    let late = response(None, generation, Ok(Default::default()));
    assert_eq!(tree.apply_response(late), None);
    assert_eq!(tree.provider(), None);
}

#[test]
fn loading_and_failure_are_local_to_one_parent() {
    let mut tree = tree();
    let effects = answer(&mut tree, None, vec![group("staged"), item("notes")]);
    assert_eq!(requests(&effects), [(some("staged"), None, 0)]);
    assert!(tree.is_loading(), "the group's children are pending");
    fail(&mut tree, Some("staged"), "boom");
    assert_eq!(tree.parent_counts(), (2, 1));
    assert!(!tree.is_loading());
    assert_eq!(labels(&tree), ["staged", "notes"]);
}

#[test]
fn a_root_refresh_keeps_the_rows_and_reloads_groups_but_not_items() {
    let mut open = folder("open");
    open.collapsible_state = TreeCollapsibleState::Expanded;
    let root = vec![group("staged"), open];
    let mut tree = tree();
    let effects = answer(&mut tree, None, root.clone());
    let both = [(some("staged"), None, 0), (some("open"), None, 0)];
    assert_eq!(requests(&effects), both);
    answer(&mut tree, Some("staged"), vec![item("file")]);
    answer(&mut tree, Some("open"), vec![item("child")]);

    assert_eq!(requests([&refresh(&mut tree)]), [(None, None, 2)]);
    assert_eq!(labels(&tree), ["staged", "file", "open", "child"]);
    let effects = answer(&mut tree, None, root);
    assert_eq!(requests(&effects), [(some("staged"), None, 1)]);
}

#[test]
fn only_a_first_load_shows_a_loading_row() {
    let mut tree = tree();
    assert_eq!(tree.rows().len(), 1, "the root loads");
    let root = vec![group("staged"), group("empty")];
    answer(&mut tree, None, root.clone());
    assert_eq!(tree.rows().len(), 4, "each group loads");
    answer(&mut tree, Some("staged"), vec![item("file")]);
    answer(&mut tree, Some("empty"), vec![]);
    assert_eq!(tree.rows().len(), 3);

    refresh(&mut tree);
    assert_eq!(tree.rows().len(), 3, "the root loads again");
    answer(&mut tree, None, root);
    assert!(tree.is_loading());
    assert_eq!(tree.rows().len(), 3, "the groups load again");
}

#[test]
fn a_collapsed_group_stays_collapsed_across_a_refresh() {
    let mut staged = group("staged");
    staged.collapsible_state = TreeCollapsibleState::Expanded;
    let mut tree = tree();
    answer(&mut tree, None, vec![staged.clone(), item("notes")]);
    answer(&mut tree, Some("staged"), vec![item("file")]);
    assert_eq!(labels(&tree), ["staged", "file", "notes"]);
    assert_eq!(tree.collapse("staged"), Some(Vec::new()));
    assert_eq!(tree.collapse("staged"), None);
    refresh(&mut tree);
    answer(&mut tree, None, vec![staged, item("notes")]);
    answer(&mut tree, Some("staged"), vec![item("file")]);
    assert_eq!(labels(&tree), ["staged", "notes"]);
}

#[test]
fn expanding_loads_children_once() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a")]);
    assert_eq!(requests(&tree.expand("a")), [(some("a"), None, 0)]);
    answer(&mut tree, Some("a"), vec![item("b")]);
    tree.collapse("a");
    assert_eq!(labels(&tree), ["a"]);
    assert_eq!(tree.expand("a"), None);
    assert_eq!(labels(&tree), ["a", "b"]);
}

#[test]
fn the_selection_is_reported_once_and_only_while_its_row_is_loaded() {
    let mut tree = tree();
    answer(&mut tree, None, items(0..2));
    assert_eq!(tree.select(some("r1")), Some(selection(Some("r1"))));
    assert_eq!(tree.select(some("r1")), None);
    refresh(&mut tree);
    let effects = answer(&mut tree, None, items(0..1));
    assert_eq!(effects, [selection(None)]);
    assert_eq!(tree.lead(), Some("r1"), "kept for when it comes back");
    refresh(&mut tree);
    let effects = answer(&mut tree, None, items(0..2));
    assert_eq!(effects, [selection(Some("r1"))]);
}

#[test]
fn reveal_expands_unloaded_ancestors_in_turn_then_selects() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a"), folder("z")]);
    let effects = reveal(&mut tree, &["a", "b", "c"]);
    assert_eq!(requests(&effects), [(some("a"), None, 0)]);
    let effects = answer(&mut tree, Some("a"), vec![folder("b")]);
    assert_eq!(requests(&effects), [(some("b"), None, 0)]);
    assert_eq!(tree.lead(), None, "b is still loading");
    let effects = answer(&mut tree, Some("b"), vec![item("c")]);
    assert_eq!(effects, [selection(Some("c")), TreeEffect::Revealed(2)]);
    assert_eq!(labels(&tree), ["a", "b", "c", "z"]);
}

#[test]
fn reveal_waits_for_a_refresh() {
    let mut tree = tree();
    assert_eq!(reveal(&mut tree, &["a", "c"]), []);
    let stale = tree.generation(None);
    refresh(&mut tree);
    let late = response(None, stale, Ok(vec![folder("a")].into()));
    assert_eq!(tree.apply_response(late), None);
    answer(&mut tree, None, vec![folder("a")]);
    answer(&mut tree, Some("a"), vec![item("c")]);
    assert_eq!(tree.lead(), Some("c"));
}

#[test]
fn reveal_stops_at_a_missing_row_and_never_resumes() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a")]);
    reveal(&mut tree, &["a", "missing"]);
    answer(&mut tree, Some("a"), vec![folder("b")]);
    tree.invalidate(OWNER.registration, some("a")).unwrap();
    answer(&mut tree, Some("a"), vec![item("missing")]);
    assert_eq!(tree.lead(), None);
}

#[test]
fn reveal_of_a_loaded_row_does_not_wait_for_the_next_page() {
    let mut tree = tree();
    answer_page(&mut tree, None, items(0..100), true);
    assert!(tree.load_more(&None).is_some());
    let effects = reveal(&mut tree, &["r3"]);
    assert_eq!(effects, [selection(Some("r3")), TreeEffect::Revealed(3)]);
    // A row that may be on the page waits for it.
    assert_eq!(reveal(&mut tree, &["r120"]), []);
    let effects = answer(&mut tree, None, items(100..150));
    let revealed = [selection(Some("r120")), TreeEffect::Revealed(120)];
    assert_eq!(effects, revealed);
}

#[test]
fn a_page_follows_the_loaded_rows_without_repeating_them() {
    let mut tree = tree();
    answer_page(&mut tree, None, items(0..5), true);
    assert_eq!(tree.rows().pages_within(0..10).count(), 1);
    let next = tree.load_more(&None);
    assert_eq!(requests(&next), [(None, some("r4"), 0)]);
    assert_eq!(tree.load_more(&None), None, "one request at a time");
    assert_eq!(tree.rows().pages_within(0..10).count(), 0);
    answer_page(&mut tree, None, items(4..8), true);
    assert_eq!(tree.children(&None).len(), 8);
    assert!(tree.has_more(&None));

    // A page without a new row is the last.
    tree.load_more(&None);
    answer_page(&mut tree, None, items(6..8), true);
    assert!(!tree.has_more(&None));
    assert_eq!(tree.load_more(&None), None);
    assert_eq!(tree.rows().len(), 8, "nothing follows the rows");
}

#[test]
fn an_invalidation_replaces_a_page_on_its_way() {
    let mut tree = tree();
    answer_page(&mut tree, None, items(0..100), true);
    tree.load_more(&None);
    let page = tree.generation(None);
    assert_eq!(requests([&refresh(&mut tree)]), [(None, None, 100)]);
    let late = response(None, page, Ok(items(100..150).into()));
    assert_eq!(tree.apply_response(late), None);
    assert_eq!(tree.children(&None).len(), 100);
}

#[test]
fn a_failed_page_keeps_the_rows_and_loads_again_only_on_retry() {
    let mut tree = tree();
    answer_page(&mut tree, None, items(0..2), true);
    assert_eq!(tree.retry(&None), None);
    tree.load_more(&None);
    fail(
        &mut tree,
        None,
        "Error: boom\n    at getChildren (file:///a.js)",
    );
    assert_eq!(tree.load_more(&None), None);
    let rows = tree.rows();
    assert_eq!(rows.items().count(), 2);
    let Some(VisibleRow::End {
        error: Some(error), ..
    }) = rows.last()
    else {
        panic!("the rows end with the failure");
    };
    assert_eq!(error, "Couldn't load more: boom");
    assert_eq!(requests(&tree.retry(&None)), [(None, some("r1"), 0)]);
}

#[test]
fn the_children_of_a_row_page_on_their_own() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("folder"), item("after")]);
    tree.expand("folder");
    answer_page(&mut tree, Some("folder"), items(0..2), true);
    let rows = tree.rows();
    let pages = rows.pages_within(0..rows.len()).collect::<Vec<_>>();
    assert_eq!(pages, [&(3, some("folder"))]);
    let next = tree.load_more(&some("folder"));
    assert_eq!(requests(&next), [(some("folder"), some("r1"), 0)]);
    answer(&mut tree, Some("folder"), items(2..3));
    assert_eq!(labels(&tree), ["folder", "r0", "r1", "r2", "after"]);
}

#[test]
fn rows_nest_by_kind_and_keep_a_slot_for_the_arrow() {
    let mut bold = group("bold");
    bold.group_style = TreeGroupStyle::Bold;
    let mut tree = tree();
    answer(&mut tree, None, vec![group("caps"), bold]);
    answer(&mut tree, Some("caps"), vec![item("flat")]);
    answer(&mut tree, Some("bold"), vec![item("nested")]);
    let rows = tree.rows();
    let shapes = rows
        .iter()
        .map(|row| match row {
            VisibleRow::Item {
                item,
                depth,
                arrow_slot,
                ..
            } => (item.id.as_str(), *depth, *arrow_slot),
            _ => panic!("only items show"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shapes,
        [
            ("caps", 0, false),
            ("flat", 0, false),
            ("bold", 0, false),
            ("nested", 1, true),
        ]
    );
}

#[test]
fn an_inline_edit_expands_the_parent_and_shows_its_new_row_and_message() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a"), item("b")]);
    let new_row = EditTarget::New {
        parent: "a".into(),
        icon: None,
    };
    assert!(matches!(
        tree.begin_edit(new_row, true),
        Some(TreeEffect::RequestChildren { .. })
    ));
    answer(&mut tree, Some("a"), vec![item("c")]);
    tree.answer_edit("x", Some("x"), some("taken"));
    let rows = tree.rows();
    assert!(matches!(rows[1], VisibleRow::Draft { depth: 1, .. }));
    assert!(
        matches!(&rows[2], VisibleRow::EditMessage { message, depth: 1 } if message == "taken")
    );

    tree.begin_edit(EditTarget::Label("b".into()), true);
    assert_eq!(tree.rows().len(), 3, "a new edit starts without a message");
    tree.answer_edit("x", Some("x"), some("taken"));
    assert!(matches!(
        tree.rows()[3],
        VisibleRow::EditMessage { depth: 0, .. }
    ));
    tree.end_edit();
    assert_eq!(tree.rows().len(), 3);
}

fn editing(target: EditTarget, watched: bool) -> TreeState {
    let mut tree = loaded(vec![folder("a"), item("b")]);
    tree.begin_edit(target, watched);
    tree
}

fn accept(text: &str) -> Option<EditDecision> {
    Some(EditDecision::Accept(text.into()))
}

#[test]
fn a_commit_accepts_the_text_but_dismisses_an_empty_new_row() {
    let mut tree = editing(EditTarget::Label("b".into()), false);
    assert_eq!(tree.commit_edit("", false), accept(""));
    let new_row = EditTarget::New {
        parent: "a".into(),
        icon: None,
    };
    let mut tree = editing(new_row, false);
    assert_eq!(tree.commit_edit("", false), Some(EditDecision::Dismiss));
    assert_eq!(tree.commit_edit("x/y", false), accept("x/y"));
}

#[test]
fn a_watched_commit_waits_for_a_clean_answer_to_the_current_text() {
    let mut tree = editing(EditTarget::Label("b".into()), true);
    assert_eq!(tree.commit_edit("name", false), None);
    assert_eq!(tree.answer_edit("name", Some("name"), some("taken")), None);
    assert_eq!(tree.edit_message(), Some("taken"));
    assert_eq!(tree.commit_edit("name", false), None);
    // An answer for older text is dropped.
    assert_eq!(tree.answer_edit("name2", Some("name"), None), None);
    assert_eq!(tree.edit_message(), Some("taken"));
    assert_eq!(tree.commit_edit("name2", false), None);
    assert_eq!(
        tree.answer_edit("name2", Some("name2"), some("")),
        accept("name2")
    );
}

#[test]
fn focus_loss_dismisses_a_rejected_text_and_a_vanished_row_orphans_the_edit() {
    let mut tree = editing(EditTarget::Label("b".into()), true);
    tree.answer_edit("name", Some("name"), some("taken"));
    assert_eq!(tree.commit_edit("name", true), Some(EditDecision::Dismiss));
    assert!(!tree.edit_orphaned());
    tree.invalidate(OWNER.registration, None).unwrap();
    answer(&mut tree, None, vec![folder("a")]);
    assert!(tree.edit_orphaned());
}

#[test]
fn rows_flatten_again_only_when_they_change() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a"), item("b")]);
    let before = tree.rows();
    tree.select(some("b"));
    assert!(Rc::ptr_eq(&before, &tree.rows()));
    tree.expand("a");
    assert!(!Rc::ptr_eq(&before, &tree.rows()));
}

fn press(tree: &mut TreeState, key: &str) -> Option<Vec<TreeEffect>> {
    tree.key_down(&Keystroke::parse(key).unwrap(), true)
}

/// A tree whose root has loaded `rows`.
fn loaded(rows: Vec<TreeItem>) -> TreeState {
    let mut tree = tree();
    answer(&mut tree, None, rows);
    tree
}

fn action(command: &str) -> TreeAction {
    TreeAction {
        label: command.into(),
        command: command.into(),
        arguments: CommandArgumentValue::String(command.into()),
        icon: None,
        menu_only: false,
        group: None,
        order: 0.0,
        show_on_hover: false,
        toggled: false,
        multiple: false,
    }
}

/// The commands among `effects`, as `(command, arguments, rows)`.
fn invoked(effects: &[TreeEffect]) -> Vec<(String, CommandArgumentValue, Vec<String>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            TreeEffect::Invoke {
                command,
                arguments,
                rows,
                ..
            } => Some((command.clone(), arguments.clone(), rows.clone())),
            _ => None,
        })
        .collect()
}

fn gesture_arguments(gesture: &str, arguments: CommandArgumentValue) -> CommandArgumentValue {
    CommandArgumentValue::Object(
        [
            (
                "gesture".to_owned(),
                CommandArgumentValue::String(gesture.to_owned()),
            ),
            ("arguments".to_owned(), arguments),
        ]
        .into(),
    )
}

fn focused(tree: &TreeState) -> Option<(Option<String>, usize)> {
    tree.action_focus()
        .map(|focus| (focus.row.clone(), focus.index))
}

#[test]
fn a_row_command_receives_the_gesture_and_the_row_arguments() {
    let mut tree = loaded(vec![
        TreeItem {
            command: Some("example.activate".into()),
            arguments: CommandArgumentValue::String("payload".into()),
            ..item("file")
        },
        TreeItem {
            command: Some("example.activate".into()),
            ..folder("folder")
        },
    ]);
    for (gesture, name) in [
        (TreeGesture::Click, "click"),
        (TreeGesture::DoubleClick, "doubleClick"),
        (TreeGesture::MiddleClick, "middleClick"),
        (TreeGesture::RightClick, "rightClick"),
        (TreeGesture::Enter, "enter"),
    ] {
        assert_eq!(
            invoked(&tree.activate("file", gesture)),
            [(
                "example.activate".to_owned(),
                gesture_arguments(name, CommandArgumentValue::String("payload".into())),
                Vec::new()
            )]
        );
    }

    // An expandable row toggles on click and Enter only, and runs nothing.
    for (gesture, toggled) in [
        (TreeGesture::DoubleClick, false),
        (TreeGesture::MiddleClick, false),
        (TreeGesture::RightClick, false),
        (TreeGesture::Click, true),
        (TreeGesture::Enter, false),
    ] {
        assert!(invoked(&tree.activate("folder", gesture)).is_empty());
        assert_eq!(tree.is_expanded("folder"), toggled, "{gesture:?}");
    }
}

#[test]
fn a_group_header_runs_nothing_and_toggles_only_when_collapsible() {
    let header = |state| TreeItem {
        collapsible_state: state,
        command: Some("example.activate".into()),
        ..group("staged")
    };
    let with_child = |state| {
        let mut tree = loaded(vec![header(state), item("notes")]);
        answer(&mut tree, Some("staged"), vec![item("file")]);
        tree
    };

    let mut tree = with_child(TreeCollapsibleState::Expanded);
    assert!(invoked(&tree.activate("staged", TreeGesture::Click)).is_empty());
    assert_eq!(labels(&tree), ["staged", "notes"]);
    tree.activate("staged", TreeGesture::Click);
    assert_eq!(labels(&tree), ["staged", "file", "notes"]);

    let mut tree = with_child(TreeCollapsibleState::None);
    assert!(invoked(&tree.activate("staged", TreeGesture::Click)).is_empty());
    assert_eq!(labels(&tree), ["staged", "file", "notes"]);
}

#[test]
fn right_left_and_enter_toggle_a_collapsible_group() {
    let mut tree = loaded(vec![
        TreeItem {
            collapsible_state: TreeCollapsibleState::Collapsed,
            ..group("staged")
        },
        item("notes"),
    ]);
    answer(&mut tree, Some("staged"), vec![item("file")]);
    press(&mut tree, "down").unwrap();
    assert_eq!(tree.lead(), Some("staged"));
    press(&mut tree, "right").unwrap();
    assert_eq!(labels(&tree), ["staged", "file", "notes"]);
    press(&mut tree, "left").unwrap();
    assert_eq!(labels(&tree), ["staged", "notes"]);
    press(&mut tree, "enter").unwrap();
    assert_eq!(labels(&tree), ["staged", "file", "notes"]);
}

#[test]
fn arrows_skip_unselectable_rows_and_hand_back_the_edges() {
    let mut tree = loaded(vec![
        unselectable("title"),
        item("a"),
        unselectable("gap"),
        item("b"),
    ]);
    press(&mut tree, "down").unwrap();
    assert_eq!(tree.lead(), Some("a"));
    assert!(
        press(&mut tree, "down")
            .unwrap()
            .contains(&TreeEffect::Scroll(3))
    );
    assert_eq!(tree.lead(), Some("b"));
    assert!(
        press(&mut tree, "down").is_none(),
        "the last row hands Down back"
    );
    press(&mut tree, "up").unwrap();
    assert!(
        press(&mut tree, "up").is_none(),
        "the first row hands Up back"
    );
    assert_eq!(tree.lead(), Some("a"));

    // Clicking an unselectable row selects nothing.
    tree.activate("title", TreeGesture::Click);
    assert_eq!(tree.lead(), Some("a"));

    // Entering from a neighbor selects the last or first selectable row.
    tree.select_edge(true).unwrap();
    assert_eq!(tree.lead(), Some("b"));
    tree.select_edge(false).unwrap();
    assert_eq!(tree.lead(), Some("a"));
    tree.clear_selection();
    assert_eq!(tree.lead(), None);
    assert!(loaded(Vec::new()).select_edge(false).is_none());
}

#[test]
fn stale_rows_stay_navigable_during_a_refresh() {
    let mut tree = loaded(vec![item("a"), item("b")]);
    press(&mut tree, "end").unwrap();
    refresh(&mut tree);
    press(&mut tree, "up").unwrap();
    assert_eq!(tree.lead(), Some("a"));
}

#[test]
fn down_on_the_last_row_waits_for_more_and_retries_a_failure() {
    let mut tree = tree();
    answer_page(&mut tree, None, items(0..1), true);
    press(&mut tree, "down").unwrap();
    assert_eq!(press(&mut tree, "down"), Some(Vec::new()));
    tree.load_more(&None);
    fail(&mut tree, None, "offline");
    let effects = press(&mut tree, "down").unwrap();
    assert_eq!(requests(&effects), [(None, some("r0"), 0)]);
}

#[test]
fn action_focus_moves_between_actions_and_runs_one() {
    let mut tree = loaded(vec![TreeItem {
        actions: vec![action("stage"), action("discard")],
        ..item("notes")
    }]);
    tree.set_frame_actions(vec![action("refresh")]);
    press(&mut tree, "down").unwrap();
    press(&mut tree, "right").unwrap();
    assert_eq!(focused(&tree), Some((some("notes"), 0)));
    press(&mut tree, "down").unwrap();
    press(&mut tree, "down").unwrap();
    assert_eq!(focused(&tree), Some((some("notes"), 1)));
    assert!(
        press(&mut tree, "a").is_none(),
        "other keys are not claimed"
    );
    assert_eq!(
        invoked(&press(&mut tree, "enter").unwrap()),
        [(
            "discard".to_owned(),
            CommandArgumentValue::String("discard".into()),
            ids(&["notes"])
        )]
    );

    // A running row takes no other action.
    tree.start_running("notes".into(), "discard".into());
    assert_eq!(tree.running("notes"), Some("discard"));
    assert_eq!(press(&mut tree, "enter"), Some(Vec::new()));
    assert!(
        tree.invoke_action(ids(&["notes"]), action("stage"))
            .is_none()
    );
    press(&mut tree, "escape").unwrap();
    assert_eq!(focused(&tree), None);
    press(&mut tree, "right").unwrap();
    assert_eq!(focused(&tree), Some((None, 0)), "falls back to the frame");
    tree.finish_running("notes");
    assert_eq!(tree.running("notes"), None);
}

#[test]
fn replacing_frame_actions_drops_a_stale_focus() {
    let mut tree = tree();
    tree.set_frame_actions(vec![action("a"), action("b")]);
    tree.enter_action_focus();
    assert_eq!(focused(&tree), Some((None, 0)));
    tree.set_frame_actions(vec![action("c")]);
    assert_eq!(focused(&tree), Some((None, 0)));
    tree.set_frame_actions(Vec::new());
    assert_eq!(focused(&tree), None);
}

fn matches(tree: &TreeState) -> (&str, Vec<&str>) {
    let search = tree.search().expect("a search is active");
    (
        &search.query,
        search.matches.iter().map(String::as_str).collect(),
    )
}

#[test]
fn speed_search_jumps_to_the_best_match_and_moves_between_matches() {
    let mut tree = loaded(
        ["f-alpha", "f-banana", "f-bandana", "f-cherry"]
            .map(item)
            .into(),
    );
    press(&mut tree, "b").unwrap();
    assert_eq!(tree.lead(), Some("f-banana"));
    for key in ["a", "n", "d"] {
        press(&mut tree, key).unwrap();
    }
    assert_eq!(tree.lead(), Some("f-bandana"));
    assert_eq!(matches(&tree), ("band", vec!["f-bandana"]));
    // The matched text is what the row highlights.
    let ranges = &tree.search().unwrap().ranges["f-bandana"];
    assert_eq!(ranges.as_slice(), std::slice::from_ref(&(2..6)));

    press(&mut tree, "backspace").unwrap();
    press(&mut tree, "backspace").unwrap();
    assert_eq!(matches(&tree), ("ba", vec!["f-banana", "f-bandana"]));
    for (key, selected) in [
        ("down", "f-bandana"),
        ("down", "f-banana"),
        ("up", "f-bandana"),
    ] {
        press(&mut tree, key).unwrap();
        assert_eq!(tree.lead(), Some(selected));
    }
    // Rows are highlighted, not filtered out.
    assert_eq!(labels(&tree).len(), 4);
}

#[test]
fn speed_search_ends_on_escape_enter_and_an_empty_query() {
    let mut tree = loaded(vec![
        item("f-alpha"),
        TreeItem {
            command: Some("example.activate".into()),
            ..item("f-beta")
        },
    ]);
    press(&mut tree, "z").unwrap();
    assert!(
        tree.search().is_some(),
        "a query without matches stays open"
    );
    assert_eq!(tree.lead(), None);
    press(&mut tree, "escape").unwrap();
    assert!(tree.search().is_none());

    press(&mut tree, "B").unwrap();
    assert_eq!(tree.lead(), Some("f-beta"));
    press(&mut tree, "backspace").unwrap();
    assert!(tree.search().is_none());

    // Enter ends the search and activates the selected row.
    press(&mut tree, "b").unwrap();
    assert_eq!(invoked(&press(&mut tree, "enter").unwrap()).len(), 1);
    assert!(tree.search().is_none());

    // Modified keys and a lone space do not start a search.
    assert!(press(&mut tree, "ctrl-a").is_none());
    assert!(press(&mut tree, "space").is_none());
    assert!(tree.search().is_none());
}

#[test]
fn speed_search_follows_rows_that_load_later() {
    let mut tree = loaded(vec![folder("a"), item("f-zebra")]);
    press(&mut tree, "z").unwrap();
    tree.activate("a", TreeGesture::Click);
    answer(&mut tree, Some("a"), vec![item("f-zoo")]);
    assert_eq!(matches(&tree).1, ["f-zoo", "f-zebra"]);
}

#[test]
fn the_space_below_the_rows_stands_for_the_only_root_that_takes_drops() {
    let target = |id: &str| TreeItem {
        drop_target: true,
        ..item(id)
    };
    let mut tree = tree();
    assert!(tree.space_drop_target().is_none());
    for (roots, more, expected) in [
        (vec![target("a")], false, Some("a")),
        (vec![target("a")], true, None),
        (vec![item("a")], false, None),
        (vec![target("a"), target("b")], false, None),
        (vec![target("a"), item("b")], false, None),
    ] {
        refresh(&mut tree);
        answer_page(&mut tree, None, roots, more);
        let space = tree.space_drop_target().map(|item| item.id.as_str());
        assert_eq!(space, expected);
    }
}

fn unselectable(id: &str) -> TreeItem {
    TreeItem {
        selectable: false,
        ..item(id)
    }
}

/// The lead and the selected rows.
fn selected(tree: &TreeState) -> (Option<&str>, Vec<&str>) {
    let TreeSelection { lead, ids } = tree.selection();
    (lead.as_deref(), ids.iter().map(String::as_str).collect())
}

#[test]
fn a_drag_takes_the_selection_or_selects_its_own_row() {
    fn dragged(tree: &mut TreeState, id: &str) -> Vec<String> {
        let (rows, _) = tree.start_drag(id);
        rows.iter().map(|row| row.id.clone()).collect()
    }
    let mut tree = loaded(vec![item("a"), unselectable("title"), item("b"), item("c")]);
    tree.select(some("c"));
    tree.toggle_selected("a");
    assert_eq!(dragged(&mut tree, "c"), ["a", "c"]);
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "c"]));

    assert_eq!(dragged(&mut tree, "title"), ["title"]);
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "c"]));

    assert_eq!(dragged(&mut tree, "b"), ["b"]);
    assert_eq!(selected(&tree), (Some("b"), vec!["b"]));
}

/// Press `key` as on Windows and Linux.
fn press_elsewhere(tree: &mut TreeState, key: &str) -> Option<Vec<TreeEffect>> {
    tree.key_down(&Keystroke::parse(key).unwrap(), false)
}

#[test]
fn toggling_adds_and_removes_rows_in_display_order() {
    let mut tree = loaded(items(0..4));
    tree.select(some("r2"));
    assert_eq!(
        tree.toggle_selected("r0"),
        Some(TreeEffect::SelectionChanged {
            provider: OWNER,
            selection: TreeSelection {
                lead: some("r0"),
                ids: vec!["r0".into(), "r2".into()],
            },
        })
    );
    tree.toggle_selected("r2");
    assert_eq!(selected(&tree), (Some("r2"), vec!["r0"]));
    // The next range starts at the toggled row, selected or not.
    tree.select_range("r3");
    assert_eq!(selected(&tree), (Some("r3"), vec!["r2", "r3"]));
}

#[test]
fn a_range_runs_from_the_anchor_and_skips_unselectable_rows() {
    let mut tree = loaded(vec![
        item("a"),
        unselectable("title"),
        item("b"),
        item("c"),
        item("d"),
    ]);
    tree.select_range("b");
    assert_eq!(selected(&tree), (Some("b"), vec!["b"]), "no anchor yet");
    tree.select_range("d");
    assert_eq!(selected(&tree), (Some("d"), vec!["b", "c", "d"]));
    tree.select_range("a");
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "b"]));

    tree.toggle_selected("d");
    tree.add_range("c");
    assert_eq!(selected(&tree), (Some("c"), vec!["a", "b", "c", "d"]));

    assert_eq!(tree.select_range("title"), None);
    assert_eq!(tree.toggle_selected("title"), None);
    assert_eq!(tree.move_lead("title"), None);
    assert_eq!(selected(&tree), (Some("c"), vec!["a", "b", "c", "d"]));
}

#[test]
fn shift_extends_with_the_keyboard_and_an_arrow_selects_one_row_again() {
    let mut tree = loaded(items(0..4));
    tree.select(some("r1"));
    press(&mut tree, "shift-down").unwrap();
    press(&mut tree, "shift-down").unwrap();
    assert_eq!(selected(&tree), (Some("r3"), vec!["r1", "r2", "r3"]));
    assert_eq!(press(&mut tree, "shift-down"), Some(Vec::new()));
    press(&mut tree, "shift-up").unwrap();
    assert_eq!(selected(&tree), (Some("r2"), vec!["r1", "r2"]));
    press(&mut tree, "shift-home").unwrap();
    assert_eq!(selected(&tree), (Some("r0"), vec!["r0", "r1"]));
    press(&mut tree, "shift-end").unwrap();
    assert_eq!(selected(&tree), (Some("r3"), vec!["r1", "r2", "r3"]));

    // At the edge an arrow first reduces the selection, then leaves the tree.
    press(&mut tree, "down").unwrap();
    assert_eq!(selected(&tree), (Some("r3"), vec!["r3"]));
    assert_eq!(press(&mut tree, "down"), None);
    press(&mut tree, "shift-up").unwrap();
    press(&mut tree, "up").unwrap();
    assert_eq!(selected(&tree), (Some("r1"), vec!["r1"]));
}

#[test]
fn select_all_takes_the_visible_rows_and_the_platform_modifier() {
    let mut tree = loaded(vec![unselectable("title"), folder("a"), item("b")]);
    tree.expand("a");
    answer(&mut tree, Some("a"), vec![item("c")]);
    press(&mut tree, "cmd-a").unwrap();
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "c", "b"]));

    press(&mut tree, "end").unwrap();
    tree.collapse("a");
    assert_eq!(press(&mut tree, "ctrl-a"), None);
    assert_eq!(press_elsewhere(&mut tree, "cmd-a"), None);
    press_elsewhere(&mut tree, "ctrl-a").unwrap();
    assert_eq!(selected(&tree), (Some("b"), vec!["a", "b"]));
}

#[test]
fn ctrl_moves_and_toggles_the_lead_except_on_macos() {
    let mut tree = loaded(items(0..4));
    tree.select(some("r0"));
    press_elsewhere(&mut tree, "ctrl-down").unwrap();
    press_elsewhere(&mut tree, "ctrl-down").unwrap();
    assert_eq!(selected(&tree), (Some("r2"), vec!["r0"]));
    press_elsewhere(&mut tree, "ctrl-space").unwrap();
    assert_eq!(selected(&tree), (Some("r2"), vec!["r0", "r2"]));
    press_elsewhere(&mut tree, "ctrl-end").unwrap();
    assert_eq!(selected(&tree), (Some("r3"), vec!["r0", "r2"]));
    assert_eq!(press_elsewhere(&mut tree, "ctrl-down"), Some(Vec::new()));

    assert_eq!(press(&mut tree, "ctrl-space"), None);
    press(&mut tree, "ctrl-up").unwrap();
    assert_eq!(selected(&tree), (Some("r2"), vec!["r2"]));
}

#[test]
fn enter_activates_a_lone_row_and_leaves_several_alone() {
    let mut tree = loaded(
        items(0..3)
            .into_iter()
            .map(|row| TreeItem {
                command: Some("example.activate".into()),
                ..row
            })
            .collect(),
    );
    tree.select(some("r0"));
    tree.toggle_selected("r1");
    assert_eq!(press(&mut tree, "enter"), Some(Vec::new()));
    assert_eq!(selected(&tree), (Some("r1"), vec!["r0", "r1"]));
    tree.toggle_selected("r1");
    assert_eq!(invoked(&press(&mut tree, "enter").unwrap()).len(), 1);
    assert_eq!(selected(&tree), (Some("r0"), vec!["r0"]));
}

/// `command`, taking several rows, with the arguments `argument`.
fn multiple(command: &str, argument: &str) -> TreeAction {
    TreeAction {
        arguments: CommandArgumentValue::String(argument.into()),
        multiple: true,
        ..action(command)
    }
}

fn strings(values: &[&str]) -> CommandArgumentValue {
    CommandArgumentValue::Array(
        values
            .iter()
            .map(|value| CommandArgumentValue::String((*value).into()))
            .collect(),
    )
}

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn several_rows_share_the_multiple_actions_they_all_have() {
    let row = |id: &str, actions| TreeItem {
        actions,
        ..item(id)
    };
    let mut tree = loaded(vec![
        row(
            "a",
            vec![
                action("open"),
                multiple("stage", "a"),
                multiple("drop", "a!"),
            ],
        ),
        row("b", vec![multiple("drop", "b!"), action("open")]),
        // The same command without `multiple` does not count.
        row("c", vec![action("drop")]),
    ]);
    let commands = |tree: &TreeState, rows: &[&str]| {
        tree.actions_for_rows(&ids(rows))
            .into_iter()
            .map(|action| action.command)
            .collect::<Vec<_>>()
    };
    assert_eq!(commands(&tree, &["a"]), ["open", "stage", "drop"]);
    assert_eq!(commands(&tree, &["a", "b"]), ["drop"]);
    assert!(commands(&tree, &["a", "b", "c"]).is_empty());
    assert!(commands(&tree, &[]).is_empty());

    // The command receives an array, of one for a lone row.
    let drop = tree.actions_for_rows(&ids(&["a", "b"])).remove(0);
    let run = |tree: &TreeState, rows: &[&str]| {
        invoked(&Vec::from_iter(tree.invoke_action(ids(rows), drop.clone())))
    };
    let several = ("drop".to_owned(), strings(&["a!", "b!"]), ids(&["a", "b"]));
    assert_eq!(run(&tree, &["a", "b"]), [several]);
    let alone = ("drop".to_owned(), strings(&["a!"]), ids(&["a"]));
    assert_eq!(run(&tree, &["a"]), [alone]);

    // One running row holds them all.
    tree.start_running("b".into(), "drop".into());
    assert!(run(&tree, &["a", "b"]).is_empty());
    tree.finish_running("b");

    // A row that is gone by the time the action runs is left out.
    refresh(&mut tree);
    answer(
        &mut tree,
        None,
        vec![row("b", vec![multiple("drop", "b!")])],
    );
    let rest = ("drop".to_owned(), strings(&["b!"]), ids(&["b"]));
    assert_eq!(run(&tree, &["a", "b"]), [rest]);
}

#[test]
fn enter_on_several_rows_runs_the_command_for_opening_them() {
    let row = |id: &str| TreeItem {
        command: Some("example.activate".into()),
        arguments: CommandArgumentValue::String(id.into()),
        ..item(id)
    };
    let mut tree = loaded(vec![row("a"), row("b"), row("c")]);
    tree.set_open_selection(some("example.open-all"));
    tree.select(some("c"));
    tree.toggle_selected("a");
    let all = (
        "example.open-all".to_owned(),
        strings(&["a", "c"]),
        Vec::new(),
    );
    assert_eq!(invoked(&press(&mut tree, "enter").unwrap()), [all]);
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "c"]));
    tree.select(some("b"));
    let invoked = invoked(&press(&mut tree, "enter").unwrap());
    assert_eq!(invoked[0].0, "example.activate");
}

#[test]
fn speed_search_and_reveal_select_one_row() {
    let mut tree = loaded(vec![item("a"), item("b"), unselectable("title")]);
    tree.select_all();
    press(&mut tree, "b").unwrap();
    assert_eq!(selected(&tree), (Some("b"), vec!["b"]));
    press(&mut tree, "cmd-a").unwrap();
    assert!(tree.search().is_none());
    reveal(&mut tree, &["a"]);
    assert_eq!(selected(&tree), (Some("a"), vec!["a"]));
    let effects = reveal(&mut tree, &["title"]);
    assert_eq!(effects, [TreeEffect::Revealed(2)]);
    assert_eq!(selected(&tree), (Some("a"), vec!["a"]));
}

#[test]
fn a_refresh_restores_missing_rows_unless_the_selection_changed() {
    let mut tree = loaded(items(0..4));
    tree.select(some("r0"));
    tree.select_range("r2");
    refresh(&mut tree);
    let effects = answer(&mut tree, None, items(0..1));
    assert_eq!(effects.len(), 1, "one change, one report");
    assert_eq!(selected(&tree), (None, vec!["r0"]));
    refresh(&mut tree);
    answer(&mut tree, None, items(0..4));
    assert_eq!(selected(&tree), (Some("r2"), vec!["r0", "r1", "r2"]));

    refresh(&mut tree);
    answer(&mut tree, None, vec![item("r0"), item("r3")]);
    tree.toggle_selected("r3");
    refresh(&mut tree);
    answer(&mut tree, None, items(0..4));
    assert_eq!(selected(&tree), (Some("r3"), vec!["r0", "r3"]));
}

#[test]
fn a_page_leaves_the_selection_and_extends_the_range_past_it() {
    let mut tree = tree();
    answer_page(&mut tree, None, items(0..2), true);
    tree.select_all();
    tree.load_more(&None);
    assert_eq!(answer(&mut tree, None, items(2..4)), []);
    assert_eq!(selected(&tree), (Some("r0"), vec!["r0", "r1"]));
    tree.select_range("r3");
    assert_eq!(selected(&tree).1, ["r0", "r1", "r2", "r3"]);
}

/// A tree of an open folder `a` with the rows `b` and `c`, then `z`.
fn with_open_folder(folder: TreeItem) -> TreeState {
    let mut tree = loaded(vec![folder, item("z")]);
    tree.expand("a");
    answer(&mut tree, Some("a"), vec![item("b"), item("c")]);
    tree
}

#[test]
fn collapsing_deselects_the_hidden_rows_and_moves_the_lead_to_the_folder() {
    let mut tree = with_open_folder(folder("a"));
    tree.select(some("z"));
    tree.toggle_selected("c");
    assert_eq!(tree.collapse("a").unwrap().len(), 1);
    assert_eq!(selected(&tree), (Some("a"), vec!["z"]));
    tree.expand("a");
    assert_eq!(selected(&tree), (Some("a"), vec!["z"]));

    // With nothing else selected, the folder is.
    tree.select(some("b"));
    tree.select_range("c");
    tree.collapse("a");
    assert_eq!(selected(&tree), (Some("a"), vec!["a"]));

    let mut tree = with_open_folder(TreeItem {
        selectable: false,
        ..folder("a")
    });
    tree.select(some("b"));
    tree.collapse("a");
    assert_eq!(selected(&tree), (None, vec![]));
}

#[test]
fn left_and_right_on_the_lead_keep_the_other_rows_selected() {
    let mut tree = with_open_folder(folder("a"));
    tree.select(some("z"));
    tree.toggle_selected("a");
    press(&mut tree, "left").unwrap();
    assert_eq!(labels(&tree), ["a", "z"]);
    press(&mut tree, "right").unwrap();
    assert_eq!(labels(&tree), ["a", "b", "c", "z"]);
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "z"]));
}

#[test]
fn single_mode_selects_one_row_whatever_the_gesture() {
    let mut tree = loaded(items(0..4));
    tree.set_selection_mode(SelectionMode::Single);
    tree.select(some("r0"));
    for (row, transition) in [
        ("r1", TreeState::toggle_selected as fn(&mut _, &_) -> _),
        ("r2", TreeState::select_range),
        ("r0", TreeState::add_range),
        ("r1", TreeState::move_lead),
    ] {
        assert_eq!(transition(&mut tree, row), Some(selection(Some(row))));
    }
    press(&mut tree, "shift-down").unwrap();
    assert_eq!(selected(&tree), (Some("r2"), vec!["r2"]));
    press_elsewhere(&mut tree, "ctrl-down").unwrap();
    assert_eq!(selected(&tree), (Some("r3"), vec!["r3"]));
    assert_eq!(press(&mut tree, "shift-down"), None);
    assert_eq!(press(&mut tree, "cmd-a"), None);
    assert_eq!(tree.select_all(), None);
}

#[test]
fn a_click_with_modifiers_selects_without_activating() {
    let keys = |keys: &str| Keystroke::parse(&format!("{keys}-x")).unwrap().modifiers;
    let mut tree = loaded(vec![
        folder("a"),
        item("b"),
        item("c"),
        unselectable("title"),
        item("d"),
    ]);
    tree.click("b", 1, &Default::default(), true);
    tree.click("a", 1, &keys("cmd"), true);
    assert_eq!(selected(&tree), (Some("a"), vec!["a", "b"]));
    assert!(!tree.is_expanded("a"));
    assert_eq!(tree.click("title", 1, &keys("cmd"), true), []);
    tree.click("d", 1, &keys("cmd-shift"), true);
    assert_eq!(selected(&tree), (Some("d"), vec!["a", "b", "c", "d"]));

    // Elsewhere Ctrl toggles, and with Shift adds a range.
    tree.click("a", 1, &keys("ctrl"), false);
    assert_eq!(selected(&tree), (Some("a"), vec!["b", "c", "d"]));
    tree.click("d", 1, &Default::default(), false);
    tree.click("a", 1, &keys("ctrl"), false);
    tree.click("b", 1, &keys("ctrl-shift"), false);
    assert_eq!(selected(&tree), (Some("b"), vec!["a", "b", "d"]));
    tree.click("c", 1, &keys("shift"), false);
    assert_eq!(selected(&tree), (Some("c"), vec!["a", "b", "c"]));

    // A tree of single rows has nothing to add to: it activates the row.
    tree.set_selection_mode(SelectionMode::Single);
    tree.click("a", 1, &keys("cmd"), true);
    assert!(tree.is_expanded("a"));
}
