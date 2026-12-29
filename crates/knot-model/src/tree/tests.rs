use super::*;
use knot_protocol::{CommandArgumentValue, TreeChildrenPage, TreeGroupStyle, TreeProviderError};

const OWNER: TreeProviderIdentity = TreeProviderIdentity {
    extension: ExtensionId::new(7),
    lifecycle: ExtensionLifecycleId::new(2),
    registration: TreeProviderRegistrationId::new(3),
};

fn item(id: &str) -> TreeItem {
    TreeItem {
        id: id.into(),
        label: id.into(),
        label_styles: Vec::new(),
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
        .map(|(_, item)| item.label.clone())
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
        selected: id.map(str::to_owned),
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
    assert!(!tree.remove_lifecycle(OWNER.extension, ExtensionLifecycleId::new(1)));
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
    assert_eq!(tree.selected(), None);
    assert!(!tree.is_expanded("a"));
    assert!(tree.rows().is_empty());

    tree.register_provider("outline", OWNER).unwrap();
    let generation = tree.generation(None);
    assert!(tree.remove_lifecycle(OWNER.extension, OWNER.lifecycle));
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
fn a_collapsed_group_stays_collapsed_across_a_refresh() {
    let mut staged = group("staged");
    staged.collapsible_state = TreeCollapsibleState::Expanded;
    let mut tree = tree();
    answer(&mut tree, None, vec![staged.clone(), item("notes")]);
    answer(&mut tree, Some("staged"), vec![item("file")]);
    assert_eq!(labels(&tree), ["staged", "file", "notes"]);
    assert!(tree.collapse("staged"));
    assert!(!tree.collapse("staged"));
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
    assert_eq!(tree.selected(), Some("r1"), "kept for when it comes back");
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
    assert_eq!(tree.selected(), None, "b is still loading");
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
    assert_eq!(tree.selected(), Some("c"));
}

#[test]
fn reveal_stops_at_a_missing_row_and_never_resumes() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a")]);
    reveal(&mut tree, &["a", "missing"]);
    answer(&mut tree, Some("a"), vec![folder("b")]);
    tree.invalidate(OWNER.registration, some("a")).unwrap();
    answer(&mut tree, Some("a"), vec![item("missing")]);
    assert_eq!(tree.selected(), None);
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
fn an_inline_edit_shows_its_new_row_and_message() {
    let mut tree = tree();
    answer(&mut tree, None, vec![folder("a"), item("b")]);
    tree.expand("a");
    answer(&mut tree, Some("a"), vec![item("c")]);
    tree.set_edit(Some(EditTarget::New {
        parent: "a".into(),
        icon: None,
    }));
    tree.set_edit_message(some("taken"));
    let rows = tree.rows();
    assert!(matches!(rows[1], VisibleRow::Draft { depth: 1, .. }));
    assert!(
        matches!(&rows[2], VisibleRow::EditMessage { message, depth: 1 } if message == "taken")
    );

    tree.set_edit(Some(EditTarget::Label("b".into())));
    assert_eq!(tree.rows().len(), 3, "a new edit starts without a message");
    tree.set_edit_message(some("taken"));
    assert!(matches!(
        tree.rows()[3],
        VisibleRow::EditMessage { depth: 0, .. }
    ));
    tree.set_edit(None);
    assert_eq!(tree.rows().len(), 3);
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
