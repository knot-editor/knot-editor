use crate::test_support::settle;
use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AppContext, Subscription, TestAppContext};

use super::{
    EditSession, EditTarget, TreeGesture, TreeProviderIdentity, TreeView, TreeViewEvent,
    TreeViewRegistrationError,
};
use knot_protocol::{
    CommandArgumentValue, ExtensionId, ExtensionLifecycleId, TreeAction, TreeChildrenPage,
    TreeChildrenResponse, TreeCollapsibleState, TreeItem, TreeItemKind, TreeProviderError,
    TreeProviderRegistrationId,
};

type CommandLog = Rc<RefCell<Vec<(String, CommandArgumentValue)>>>;

struct EventSubscriber {
    _events: CommandLog,
    _subscription: Subscription,
}

fn subscribe_commands(
    cx: &mut TestAppContext,
    tree: &gpui::Entity<TreeView>,
) -> (CommandLog, gpui::Entity<EventSubscriber>) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = events.clone();
    let sink = events.clone();
    let tree = tree.clone();
    let subscriber = cx.update(move |cx| {
        cx.new(move |cx| {
            let subscription = cx.subscribe(&tree, move |_, _, event: &TreeViewEvent, _| {
                if let TreeViewEvent::InvokeCommand {
                    command, arguments, ..
                } = event
                {
                    sink.borrow_mut().push((command.clone(), arguments.clone()));
                }
            });
            EventSubscriber {
                _events: log,
                _subscription: subscription,
            }
        })
    });
    (events, subscriber)
}

fn item(id: &str, label: &str, kind: TreeItemKind, actions: Vec<TreeAction>) -> TreeItem {
    TreeItem {
        id: id.into(),
        label: label.into(),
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
        command: Some("example.activate".into()),
        arguments: CommandArgumentValue::Null,
        kind,
        selectable: true,
        muted: false,
        status_text: Some("M".into()),
        keys: None,
        icon_color: None,
        badge: Some("warning".to_owned()),
        actions,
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

#[gpui::test]
fn provider_registration_enforces_view_and_ownership(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(3);
    let owner = TreeProviderIdentity {
        extension: ExtensionId::new(7),
        lifecycle: ExtensionLifecycleId::new(2),
        registration,
    };
    let tree = cx.new(|cx| TreeView::new("outline", "1", cx));

    tree.update(cx, |tree, cx| {
        assert_eq!(
            tree.register_provider("wrong-view", owner, Vec::new(), cx),
            Err(TreeViewRegistrationError::WrongView)
        );
        tree.register_provider("outline", owner, Vec::new(), cx)
            .unwrap();
        assert!(tree.owns_provider(registration, owner.extension, owner.lifecycle));
        assert!(!tree.owns_provider(registration, owner.extension, ExtensionLifecycleId::new(1)));
        assert_eq!(
            tree.register_provider(
                "outline",
                TreeProviderIdentity {
                    extension: ExtensionId::new(8),
                    lifecycle: ExtensionLifecycleId::new(1),
                    registration: TreeProviderRegistrationId::new(4),
                },
                Vec::new(),
                cx,
            ),
            Err(TreeViewRegistrationError::ProviderInUse)
        );
        assert_eq!(
            tree.unregister_provider(TreeProviderRegistrationId::new(4), cx),
            Err(TreeViewRegistrationError::ProviderNotFound)
        );
        assert!(tree.owns_provider(registration, owner.extension, owner.lifecycle));
    });
}

#[gpui::test]
fn stale_and_disposed_tree_responses_are_ignored(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(3);
    let tree = cx.new(|cx| TreeView::new("outline", "1", cx));
    let stale_generation = tree.update(cx, |tree, cx| {
        tree.register_provider(
            "outline",
            TreeProviderIdentity {
                extension: ExtensionId::new(7),
                lifecycle: ExtensionLifecycleId::new(2),
                registration,
            },
            Vec::new(),
            cx,
        )
        .unwrap();
        let stale_generation = tree.children[&None].generation;
        tree.invalidate(registration, None, cx).unwrap();
        stale_generation
    });

    let view = cx.read(|cx| tree.read(cx).instance_id());
    tree.update(cx, |tree, cx| {
        assert!(!tree.apply_response(
            TreeChildrenResponse {
                registration,
                window: "1".into(),
                view,
                parent_id: None,
                generation: stale_generation,
                result: Ok(Default::default()),
            },
            cx,
        ));
        let current_generation = tree.children[&None].generation;
        assert!(
            tree.apply_response(
                TreeChildrenResponse {
                    registration,
                    window: "1".into(),
                    view,
                    parent_id: None,
                    generation: current_generation,
                    result: Ok(vec![TreeItem {
                        id: "root".into(),
                        label: "Root".into(),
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
                        arguments: knot_protocol::CommandArgumentValue::Null,
                        kind: knot_protocol::TreeItemKind::Item,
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
                    }]
                    .into()),
                },
                cx,
            )
        );
        assert_eq!(tree.children[&None].items[0].id, "root");
        tree.unregister_provider(registration, cx).unwrap();
        assert!(!tree.apply_response(
            TreeChildrenResponse {
                registration,
                window: "1".into(),
                view,
                parent_id: None,
                generation: current_generation,
                result: Ok(Default::default()),
            },
            cx,
        ));
        tree.register_provider(
            "outline",
            TreeProviderIdentity {
                extension: ExtensionId::new(7),
                lifecycle: ExtensionLifecycleId::new(2),
                registration,
            },
            Vec::new(),
            cx,
        )
        .unwrap();
        let lifecycle_generation = tree.children[&None].generation;
        tree.remove_lifecycle(ExtensionId::new(7), ExtensionLifecycleId::new(2), cx);
        assert!(!tree.apply_response(
            TreeChildrenResponse {
                registration,
                window: "1".into(),
                view,
                parent_id: None,
                generation: lifecycle_generation,
                result: Ok(Default::default()),
            },
            cx,
        ));
    });
}

fn owner(registration: TreeProviderRegistrationId) -> TreeProviderIdentity {
    TreeProviderIdentity {
        extension: ExtensionId::new(7),
        lifecycle: ExtensionLifecycleId::new(2),
        registration,
    }
}

fn response(
    registration: TreeProviderRegistrationId,
    view: knot_protocol::ViewId,
    parent_id: Option<String>,
    generation: u64,
    items: Vec<TreeItem>,
) -> TreeChildrenResponse {
    TreeChildrenResponse {
        registration,
        window: "1".into(),
        view,
        parent_id,
        generation,
        result: Ok(items.into()),
    }
}

fn tree(cx: &mut TestAppContext) -> gpui::Entity<TreeView> {
    cx.new(|cx| TreeView::new("example.git", "1", cx))
}

#[gpui::test]
fn groups_fetch_children_and_are_not_activated(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(5);
    let tree = tree(cx);
    let (events, _subscriber) = subscribe_commands(cx, &tree);
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                None,
                generation,
                vec![
                    item("staged", "Staged", TreeItemKind::Group, Vec::new()),
                    item("notes", "notes.txt", TreeItemKind::Item, Vec::new()),
                ],
            ),
            cx,
        ));
    });

    let group_generation =
        cx.read(|cx| tree.read(cx).children[&Some("staged".to_owned())].generation);
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                Some("staged".into()),
                group_generation,
                vec![item("file", "file.rs", TreeItemKind::Item, Vec::new())],
            ),
            cx,
        ));
    });
    assert_eq!(
        cx.read(|cx| tree.read(cx).visible_labels()),
        ["Staged", "file.rs", "notes.txt"]
    );

    tree.update(cx, |tree, cx| {
        tree.activate("staged", TreeGesture::Click, cx)
    });
    assert!(
        events.borrow().is_empty(),
        "a group header is not activatable"
    );

    tree.update(cx, |tree, cx| {
        tree.activate("notes", TreeGesture::Click, cx)
    });
    let events = events.borrow();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "example.activate");
    assert_eq!(
        events[0].1,
        gesture_arguments("click", CommandArgumentValue::Null)
    );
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

#[gpui::test]
fn a_row_command_receives_the_gesture_and_the_row_arguments(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(8);
    let tree = tree(cx);
    let (events, _subscriber) = subscribe_commands(cx, &tree);
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    let mut file = item("file", "file.rs", TreeItemKind::Item, Vec::new());
    file.arguments = CommandArgumentValue::String("payload".into());
    let mut folder = item("folder", "folder", TreeItemKind::Item, Vec::new());
    folder.collapsible_state = TreeCollapsibleState::Collapsed;
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(registration, view, None, generation, vec![file, folder]),
            cx
        ));
    });
    for (gesture, name) in [
        (TreeGesture::Click, "click"),
        (TreeGesture::DoubleClick, "doubleClick"),
        (TreeGesture::MiddleClick, "middleClick"),
        (TreeGesture::RightClick, "rightClick"),
        (TreeGesture::Enter, "enter"),
    ] {
        tree.update(cx, |tree, cx| tree.activate("file", gesture, cx));
        let last = events.borrow().last().cloned().unwrap();
        assert_eq!(
            last.1,
            gesture_arguments(name, CommandArgumentValue::String("payload".into()))
        );
    }
    assert_eq!(events.borrow().len(), 5);

    // An expandable row toggles on click and Enter only.
    let expanded =
        |cx: &mut TestAppContext| cx.read(|cx| tree.read(cx).expanded.contains("folder"));
    for (gesture, toggled) in [
        (TreeGesture::DoubleClick, false),
        (TreeGesture::MiddleClick, false),
        (TreeGesture::RightClick, false),
        (TreeGesture::Click, true),
        (TreeGesture::Enter, false),
    ] {
        tree.update(cx, |tree, cx| tree.activate("folder", gesture, cx));
        assert_eq!(expanded(cx), toggled, "{gesture:?}");
    }
    assert_eq!(events.borrow().len(), 5, "folders run no command");
}

#[gpui::test]
fn set_frame_actions_replaces_the_toolbar_and_drops_a_stale_focus(cx: &mut TestAppContext) {
    let tree = tree(cx);
    let action = |label: &str, toggled| TreeAction {
        label: label.into(),
        command: "example.run".into(),
        arguments: CommandArgumentValue::Null,
        icon: None,
        menu_only: false,
        group: None,
        order: 0.0,
        show_on_hover: false,
        toggled,
    };
    tree.update(cx, |tree, cx| {
        tree.register_provider(
            "example.git",
            owner(TreeProviderRegistrationId::new(6)),
            vec![action("A", false), action("B", false)],
            cx,
        )
        .unwrap();
        tree.enter_action_focus(cx);
        assert_eq!(tree.action_focus_for_test(), Some((None, 0)));
        tree.set_frame_actions(vec![action("C", true)], cx);
        assert_eq!(tree.frame_actions_for_test(), vec![action("C", true)]);
        assert_eq!(tree.action_focus_for_test(), Some((None, 0)));
        tree.set_frame_actions(Vec::new(), cx);
        assert_eq!(tree.action_focus_for_test(), None);
    });
}

#[gpui::test]
fn actions_carry_arguments_and_enter_keyboard_focus(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(6);
    let tree = tree(cx);
    let (events, _subscriber) = subscribe_commands(cx, &tree);
    let frame_action = TreeAction {
        label: "Refresh".into(),
        command: "example.refresh".into(),
        arguments: CommandArgumentValue::Null,
        icon: None,
        menu_only: false,
        group: None,
        order: 0.0,
        show_on_hover: false,
        toggled: false,
    };
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), vec![frame_action], cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    let stage = TreeAction {
        label: "Stage".into(),
        command: "example.stage".into(),
        arguments: CommandArgumentValue::Object(
            [(
                "path".into(),
                CommandArgumentValue::String("notes.txt".into()),
            )]
            .into(),
        ),
        icon: Some("action.stage".into()),
        menu_only: false,
        group: None,
        order: 0.0,
        show_on_hover: false,
        toggled: false,
    };
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                None,
                generation,
                vec![item(
                    "notes",
                    "notes.txt",
                    TreeItemKind::Item,
                    vec![stage.clone()],
                )],
            ),
            cx,
        ));
        assert!(tree.select_item("notes", cx));
        tree.enter_action_focus(cx);
        assert_eq!(
            tree.action_focus_for_test(),
            Some((Some("notes".into()), 0))
        );
        tree.invoke_action(Some("notes".into()), stage.clone(), cx);
    });
    let events = events.borrow();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "example.stage");
    assert_eq!(events[0].1, stage.arguments);
}

#[gpui::test]
fn arrow_keys_move_selection_across_visible_rows(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(9);
    let tree = tree(cx);
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                None,
                generation,
                vec![
                    item("a", "a.rs", TreeItemKind::Item, Vec::new()),
                    item("b", "b.rs", TreeItemKind::Item, Vec::new()),
                    item("c", "c.rs", TreeItemKind::Item, Vec::new()),
                ],
            ),
            cx,
        ));
    });
    let press = |key: &str, cx: &mut TestAppContext| {
        let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
        tree.update(cx, |tree, cx| tree.key_down(&keystroke, cx));
        cx.read(|cx| tree.read(cx).selected.clone())
    };
    assert_eq!(press("down", cx).as_deref(), Some("a"));
    assert_eq!(press("down", cx).as_deref(), Some("b"));
    assert_eq!(press("down", cx).as_deref(), Some("c"));
    assert_eq!(press("down", cx).as_deref(), Some("c"));
    assert_eq!(press("up", cx).as_deref(), Some("b"));

    // Stale rows stay navigable while a root refresh is in flight.
    tree.update(cx, |tree, cx| {
        tree.invalidate(registration, None, cx).unwrap();
    });
    assert_eq!(press("up", cx).as_deref(), Some("a"));
}

#[gpui::test]
fn arrows_skip_unselectable_rows_and_hand_back_the_edges(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(9);
    let tree = tree(cx);
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    let unselectable = |id: &str| TreeItem {
        selectable: false,
        ..item(id, id, TreeItemKind::Item, Vec::new())
    };
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                None,
                generation,
                vec![
                    unselectable("title"),
                    item("a", "a", TreeItemKind::Item, Vec::new()),
                    unselectable("gap"),
                    item("b", "b", TreeItemKind::Item, Vec::new()),
                ],
            ),
            cx,
        ));
    });
    let selected = |cx: &mut TestAppContext| cx.read(|cx| tree.read(cx).selected.clone());
    assert!(press(&tree, "down", cx));
    assert_eq!(selected(cx).as_deref(), Some("a"));
    assert!(press(&tree, "down", cx));
    assert_eq!(selected(cx).as_deref(), Some("b"));
    assert!(!press(&tree, "down", cx), "the last row hands Down back");
    assert_eq!(selected(cx).as_deref(), Some("b"));
    assert!(press(&tree, "up", cx));
    assert!(!press(&tree, "up", cx), "the first row hands Up back");
    assert_eq!(selected(cx).as_deref(), Some("a"));

    // Clicking an unselectable row selects nothing.
    tree.update(cx, |tree, cx| {
        tree.activate("title", TreeGesture::Click, cx)
    });
    assert_eq!(selected(cx).as_deref(), Some("a"));

    // Entering from a neighbor selects the last or first selectable row.
    assert!(tree.update(cx, |tree, cx| tree.select_edge(true, cx)));
    assert_eq!(selected(cx).as_deref(), Some("b"));
    assert!(tree.update(cx, |tree, cx| tree.select_edge(false, cx)));
    assert_eq!(selected(cx).as_deref(), Some("a"));

    let empty = cx.new(|cx| TreeView::new("example.git", "1", cx));
    assert!(!empty.update(cx, |tree, cx| tree.select_edge(false, cx)));
}

#[gpui::test]
fn loading_and_error_states_are_local_to_one_parent(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(8);
    let tree = cx.new(|cx| TreeView::new("example.git", "1", cx));
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                None,
                generation,
                vec![
                    item("staged", "Staged", TreeItemKind::Group, Vec::new()),
                    item("notes", "notes.txt", TreeItemKind::Item, Vec::new()),
                ],
            ),
            cx,
        ));
        assert!(tree.is_loading(), "the group child request is pending");

        let group_generation = tree.children[&Some("staged".to_owned())].generation;
        assert!(tree.apply_response(
            TreeChildrenResponse {
                registration,
                window: "1".into(),
                view,
                parent_id: Some("staged".into()),
                generation: group_generation,
                result: Err(TreeProviderError {
                    message: "boom".into(),
                }),
            },
            cx,
        ));
        assert_eq!(tree.lifecycle_state(), (true, 2, false, 1));
        assert_eq!(tree.visible_labels(), ["Staged", "notes.txt"]);
    });
}

#[gpui::test]
fn root_refresh_keeps_rows_and_reloads_group_children(cx: &mut TestAppContext) {
    let registration = TreeProviderRegistrationId::new(7);
    let tree = cx.new(|cx| TreeView::new("example.git", "1", cx));
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(
            response(
                registration,
                view,
                None,
                generation,
                vec![item("staged", "Staged", TreeItemKind::Group, Vec::new())],
            ),
            cx,
        ));
        let group_generation = tree.children[&Some("staged".to_owned())].generation;
        assert!(tree.apply_response(
            response(
                registration,
                view,
                Some("staged".into()),
                group_generation,
                vec![item("file", "file.rs", TreeItemKind::Item, Vec::new())],
            ),
            cx,
        ));
        assert_eq!(tree.visible_labels(), ["Staged", "file.rs"]);

        // A root refresh marks the root loading but keeps stale rows so
        // keyboard navigation stays usable while the refetch is pending.
        tree.invalidate(registration, None, cx).unwrap();
        assert!(tree.is_loading());
        assert_eq!(tree.visible_labels(), ["Staged", "file.rs"]);

        // The refreshed root reloads group children even when cached.
        let refreshed = tree.children[&None].generation;
        tree.apply_response(
            response(
                registration,
                view,
                None,
                refreshed,
                vec![item("staged", "Staged", TreeItemKind::Group, Vec::new())],
            ),
            cx,
        );
        let reloaded = tree.children[&Some("staged".to_owned())].generation;
        assert!(reloaded > group_generation);
    });
}

#[test]
fn only_expandable_item_rows_have_a_disclosure_icon() {
    let mut expandable = item("a", "a", TreeItemKind::Item, Vec::new());
    expandable.collapsible_state = TreeCollapsibleState::Collapsed;
    assert_eq!(
        TreeView::disclosure_name(&expandable, false),
        Some("tree.collapsed")
    );
    assert_eq!(
        TreeView::disclosure_name(&expandable, true),
        Some("tree.expanded")
    );
    let leaf = item("b", "b", TreeItemKind::Item, Vec::new());
    assert_eq!(TreeView::disclosure_name(&leaf, false), None);
    let mut group = item("c", "c", TreeItemKind::Group, Vec::new());
    group.collapsible_state = TreeCollapsibleState::Expanded;
    assert_eq!(
        TreeView::disclosure_name(&group, true),
        Some("tree.expanded")
    );
    group.collapsible_state = TreeCollapsibleState::None;
    assert_eq!(TreeView::disclosure_name(&group, true), None);
}

/// A tree with a root of `root` and `file.rs` under the group `staged`.
fn grouped(
    cx: &mut TestAppContext,
    state: TreeCollapsibleState,
    selectable: bool,
) -> (
    gpui::Entity<TreeView>,
    TreeProviderRegistrationId,
    knot_protocol::ViewId,
    TreeItem,
) {
    let registration = TreeProviderRegistrationId::new(7);
    let tree = cx.new(|cx| TreeView::new("example.git", "1", cx));
    let mut group = item("staged", "Staged", TreeItemKind::Group, Vec::new());
    group.collapsible_state = state;
    group.selectable = selectable;
    let generation = tree.update(cx, |tree, cx| {
        tree.register_provider("example.git", owner(registration), Vec::new(), cx)
            .unwrap();
        tree.root_generation()
    });
    let view = cx.read(|cx| tree.read(cx).instance_id());
    answer_grouped(cx, &tree, registration, view, generation, &group);
    (tree, registration, view, group)
}

fn answer_grouped(
    cx: &mut TestAppContext,
    tree: &gpui::Entity<TreeView>,
    registration: TreeProviderRegistrationId,
    view: knot_protocol::ViewId,
    generation: u64,
    group: &TreeItem,
) {
    let root = vec![
        group.clone(),
        item("notes", "notes.txt", TreeItemKind::Item, Vec::new()),
    ];
    tree.update(cx, |tree, cx| {
        assert!(tree.apply_response(response(registration, view, None, generation, root), cx));
        let group_generation = tree.children[&Some("staged".to_owned())].generation;
        assert!(tree.apply_response(
            response(
                registration,
                view,
                Some("staged".into()),
                group_generation,
                vec![item("file", "file.rs", TreeItemKind::Item, Vec::new())],
            ),
            cx,
        ));
    });
}

fn labels(tree: &gpui::Entity<TreeView>, cx: &mut TestAppContext) -> Vec<String> {
    cx.read(|cx| tree.read(cx).visible_labels())
}

#[gpui::test]
fn a_collapsible_group_toggles_on_click(cx: &mut TestAppContext) {
    let (tree, ..) = grouped(cx, TreeCollapsibleState::Expanded, true);
    assert_eq!(labels(&tree, cx), ["Staged", "file.rs", "notes.txt"]);
    tree.update(cx, |tree, cx| tree.activate_row_for_test("staged", cx));
    assert_eq!(labels(&tree, cx), ["Staged", "notes.txt"]);
    tree.update(cx, |tree, cx| tree.activate_row_for_test("staged", cx));
    assert_eq!(labels(&tree, cx), ["Staged", "file.rs", "notes.txt"]);
}

#[gpui::test]
fn a_collapsible_group_takes_the_keyboard(cx: &mut TestAppContext) {
    let (tree, ..) = grouped(cx, TreeCollapsibleState::Collapsed, true);
    assert_eq!(labels(&tree, cx), ["Staged", "notes.txt"]);
    assert!(press(&tree, "down", cx));
    assert_eq!(
        cx.read(|cx| tree.read(cx).selected.clone()).as_deref(),
        Some("staged")
    );
    assert!(press(&tree, "right", cx));
    assert_eq!(labels(&tree, cx), ["Staged", "file.rs", "notes.txt"]);
    assert!(press(&tree, "left", cx));
    assert_eq!(labels(&tree, cx), ["Staged", "notes.txt"]);
    assert!(press(&tree, "enter", cx));
    assert_eq!(labels(&tree, cx), ["Staged", "file.rs", "notes.txt"]);
}

#[gpui::test]
fn a_group_without_collapsing_stays_open_and_unselectable(cx: &mut TestAppContext) {
    let (tree, ..) = grouped(cx, TreeCollapsibleState::None, false);
    assert!(press(&tree, "down", cx));
    assert_eq!(
        cx.read(|cx| tree.read(cx).selected.clone()).as_deref(),
        Some("file")
    );
    tree.update(cx, |tree, cx| tree.activate_row_for_test("staged", cx));
    assert_eq!(labels(&tree, cx), ["Staged", "file.rs", "notes.txt"]);
}

#[gpui::test]
fn a_collapsed_group_stays_collapsed_across_a_root_invalidation(cx: &mut TestAppContext) {
    let (tree, registration, view, group) = grouped(cx, TreeCollapsibleState::Expanded, true);
    tree.update(cx, |tree, cx| tree.activate_row_for_test("staged", cx));
    let generation = tree.update(cx, |tree, cx| {
        tree.invalidate(registration, None, cx).unwrap();
        tree.children[&None].generation
    });
    answer_grouped(cx, &tree, registration, view, generation, &group);
    assert_eq!(labels(&tree, cx), ["Staged", "notes.txt"]);
}

#[gpui::test]
fn row_icons_follow_the_item_name_and_fall_back_when_unknown(cx: &mut TestAppContext) {
    use knot_model::icons::IconDefinition;
    let mut named = item("a", "a", TreeItemKind::Item, Vec::new());
    cx.update(|cx| {
        assert!(TreeView::icon(&named, false, cx).is_none());
        named.icon = Some("folder".into());
        assert!(TreeView::icon(&named, false, cx).is_some());
        named.icon = Some(knot_protocol::IconRef::Folder {
            folder: "src".into(),
        });
        assert_eq!(
            TreeView::icon_definition(&named, false, cx),
            Some(IconDefinition::lucide("folder"))
        );
        assert_eq!(
            TreeView::icon_definition(&named, true, cx),
            Some(IconDefinition::lucide("folder-open"))
        );
        assert_eq!(
            crate::app::icons::icon_definition("folder", cx),
            IconDefinition::lucide("folder")
        );
        assert_eq!(
            crate::app::icons::icon_definition("no.such.icon", cx),
            IconDefinition::lucide("circle-question-mark")
        );
    });
}

/// A tree with a root folder `a` holding a folder `b` that holds a file `c`,
/// answering only the requests the test allows through.
struct RevealFixture {
    tree: gpui::Entity<TreeView>,
    registration: TreeProviderRegistrationId,
    view: knot_protocol::ViewId,
}

impl RevealFixture {
    fn new(cx: &mut TestAppContext) -> Self {
        let registration = TreeProviderRegistrationId::new(11);
        let tree = tree(cx);
        tree.update(cx, |tree, cx| {
            tree.register_provider("example.git", owner(registration), Vec::new(), cx)
                .unwrap();
        });
        let view = cx.read(|cx| tree.read(cx).instance_id());
        Self {
            tree,
            registration,
            view,
        }
    }

    fn generation(&self, cx: &mut TestAppContext, parent: Option<&str>) -> u64 {
        cx.read(|cx| self.tree.read(cx).children[&parent.map(str::to_owned)].generation)
    }

    fn answer(&self, cx: &mut TestAppContext, parent: Option<&str>, ids: &[&str]) -> bool {
        let generation = self.generation(cx, parent);
        self.answer_generation(cx, parent, generation, ids)
    }

    fn answer_generation(
        &self,
        cx: &mut TestAppContext,
        parent: Option<&str>,
        generation: u64,
        ids: &[&str],
    ) -> bool {
        let items = ids
            .iter()
            .map(|id| {
                let mut row = item(id, id, TreeItemKind::Item, Vec::new());
                if !id.starts_with('f') {
                    row.collapsible_state = TreeCollapsibleState::Collapsed;
                }
                row
            })
            .collect();
        self.tree.update(cx, |tree, cx| {
            tree.apply_response(
                response(
                    self.registration,
                    self.view,
                    parent.map(str::to_owned),
                    generation,
                    items,
                ),
                cx,
            )
        })
    }

    fn labels(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.read(|cx| self.tree.read(cx).visible_labels())
    }

    fn selected(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.read(|cx| self.tree.read(cx).selected_item_id())
    }

    fn reveal(&self, cx: &mut TestAppContext, path: &[&str]) {
        let path = path.iter().map(|id| (*id).to_owned()).collect();
        self.tree.update(cx, |tree, cx| tree.reveal(path, cx));
    }
}

#[gpui::test]
fn reveal_expands_unloaded_ancestors_in_turn_then_selects(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    fixture.answer(cx, None, &["a", "z"]);
    fixture.reveal(cx, &["a", "b", "f-c"]);
    // Waiting for the children of a.
    assert_eq!(fixture.labels(cx), ["a", "z"]);
    assert_eq!(fixture.selected(cx), None);
    fixture.answer(cx, Some("a"), &["b"]);
    assert_eq!(fixture.selected(cx), None, "b is still loading");
    fixture.answer(cx, Some("b"), &["f-c"]);
    assert_eq!(fixture.labels(cx), ["a", "b", "f-c", "z"]);
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-c"));
}

#[gpui::test]
fn reveal_waits_for_a_refresh_and_drops_stale_answers(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    // The root is still loading when the reveal starts.
    fixture.reveal(cx, &["a", "f-c"]);
    let stale = fixture.generation(cx, None);
    cx.read(|cx| assert!(fixture.tree.read(cx).is_loading()));
    fixture.tree.update(cx, |tree, cx| tree.refresh_root(cx));
    // The first answer is for a superseded generation and changes nothing.
    assert!(!fixture.answer_generation(cx, None, stale, &["a"]));
    assert_eq!(fixture.selected(cx), None);
    fixture.answer(cx, None, &["a"]);
    fixture.answer(cx, Some("a"), &["f-c"]);
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-c"));
}

#[gpui::test]
fn reveal_stops_at_a_missing_row_and_never_resumes(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    fixture.answer(cx, None, &["a"]);
    fixture.reveal(cx, &["a", "missing", "f-c"]);
    fixture.answer(cx, Some("a"), &["b"]);
    assert_eq!(fixture.selected(cx), None);
    // A later load does not select the abandoned target.
    fixture.tree.update(cx, |tree, cx| {
        tree.refresh_root(cx);
    });
    fixture.answer(cx, None, &["a"]);
    assert_eq!(fixture.selected(cx), None);
}

#[gpui::test]
fn reveal_of_a_loaded_row_selects_it_at_once(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    fixture.answer(cx, None, &["a", "z"]);
    fixture.reveal(cx, &["z"]);
    assert_eq!(fixture.selected(cx).as_deref(), Some("z"));
}

fn press(tree: &gpui::Entity<TreeView>, key: &str, cx: &mut TestAppContext) -> bool {
    let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
    tree.update(cx, |tree, cx| tree.key_down(&keystroke, cx))
}

#[gpui::test]
fn speed_search_jumps_to_the_best_match_and_moves_between_matches(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    fixture.answer(cx, None, &["f-alpha", "f-banana", "f-bandana", "f-cherry"]);
    let tree = &fixture.tree;
    let search = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            tree.read(cx)
                .search
                .as_ref()
                .map(|search| (search.query.clone(), search.matches.clone(), search.current))
        })
    };

    assert!(press(tree, "b", cx));
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-banana"));
    assert!(press(tree, "a", cx));
    assert!(press(tree, "n", cx));
    assert!(press(tree, "d", cx));
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-bandana"));
    let (query, matches, _) = search(cx).unwrap();
    assert_eq!(query, "band");
    assert_eq!(matches, ["f-bandana"]);
    // The matched text is what the row highlights.
    cx.read(|cx| {
        let ranges = &tree.read(cx).search.as_ref().unwrap().ranges["f-bandana"];
        assert_eq!(ranges.len(), 1);
        assert_eq!((ranges[0].start, ranges[0].end), (2, 6));
    });

    assert!(press(tree, "backspace", cx));
    assert!(press(tree, "backspace", cx));
    let (query, matches, _) = search(cx).unwrap();
    assert_eq!(query, "ba");
    assert_eq!(matches, ["f-banana", "f-bandana"]);
    assert!(press(tree, "down", cx));
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-bandana"));
    assert!(press(tree, "down", cx));
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-banana"));
    assert!(press(tree, "up", cx));
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-bandana"));
    // Rows are highlighted, not filtered out.
    assert_eq!(fixture.labels(cx).len(), 4);
}

#[gpui::test]
fn speed_search_ends_on_escape_enter_and_an_empty_query(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    fixture.answer(cx, None, &["f-alpha", "f-beta"]);
    let tree = &fixture.tree;
    let active = |cx: &mut TestAppContext| cx.read(|cx| tree.read(cx).search.is_some());

    assert!(press(tree, "z", cx));
    assert!(active(cx), "a query without matches stays open");
    assert_eq!(fixture.selected(cx), None);
    assert!(press(tree, "escape", cx));
    assert!(!active(cx));

    assert!(press(tree, "B", cx));
    assert_eq!(fixture.selected(cx).as_deref(), Some("f-beta"));
    assert!(press(tree, "backspace", cx));
    assert!(!active(cx));

    // Enter ends the search and activates the selected row.
    let (events, _subscriber) = subscribe_commands(cx, tree);
    assert!(press(tree, "a", cx));
    assert!(press(tree, "enter", cx));
    assert!(!active(cx));
    assert_eq!(events.borrow().len(), 1);

    // Modified keys and a lone space do not start a search.
    assert!(!press(tree, "ctrl-a", cx));
    assert!(!press(tree, "space", cx));
    assert!(!active(cx));
}

#[gpui::test]
fn speed_search_follows_rows_that_load_later(cx: &mut TestAppContext) {
    let fixture = RevealFixture::new(cx);
    fixture.answer(cx, None, &["a", "f-zebra"]);
    assert!(press(&fixture.tree, "z", cx));
    fixture.tree.update(cx, |tree, cx| {
        tree.activate("a", TreeGesture::Click, cx);
    });
    fixture.answer(cx, Some("a"), &["f-zoo"]);
    let matches = cx.read(|cx| {
        fixture
            .tree
            .read(cx)
            .search
            .as_ref()
            .unwrap()
            .matches
            .clone()
    });
    assert_eq!(matches, ["f-zoo", "f-zebra"]);
}

/// A tree in a window, with the folder `a` and the file `f-b` loaded.
struct EditFixture {
    window: gpui::WindowHandle<TreeView>,
    registration: TreeProviderRegistrationId,
    view: knot_protocol::ViewId,
}

impl EditFixture {
    fn new(cx: &mut TestAppContext) -> Self {
        let registration = TreeProviderRegistrationId::new(21);
        let window = cx.add_window(|_, cx| TreeView::new("example.git", "1", cx));
        window
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        let view = window
            .update(cx, |tree, _, cx| {
                tree.register_provider("example.git", owner(registration), Vec::new(), cx)
                    .unwrap();
                tree.instance_id()
            })
            .unwrap();
        let fixture = Self {
            window,
            registration,
            view,
        };
        fixture.answer(cx, None, &["a", "f-b"]);
        // An edit starts while the tree has focus.
        fixture
            .window
            .update(cx, |tree, window, cx| tree.focus.focus(window, cx))
            .unwrap();
        draw(cx, fixture.window);
        fixture
    }

    fn answer(&self, cx: &mut TestAppContext, parent: Option<&str>, ids: &[&str]) {
        self.window
            .update(cx, |tree, _, cx| {
                let generation = tree.children[&parent.map(str::to_owned)].generation;
                let items = ids
                    .iter()
                    .map(|id| {
                        let mut row = item(id, id, TreeItemKind::Item, Vec::new());
                        if !id.starts_with('f') {
                            row.collapsible_state = TreeCollapsibleState::Collapsed;
                        }
                        row
                    })
                    .collect();
                assert!(tree.apply_response(
                    response(
                        self.registration,
                        self.view,
                        parent.map(str::to_owned),
                        generation,
                        items
                    ),
                    cx
                ));
            })
            .unwrap();
    }

    fn begin(
        &self,
        cx: &mut TestAppContext,
        target: EditTarget,
        value: &str,
        selection: Option<std::ops::Range<usize>>,
        watching: bool,
    ) -> Option<EditSession> {
        let session = self
            .window
            .update(cx, |tree, window, cx| {
                tree.begin_edit(target, value.into(), selection, watching, window, cx)
            })
            .unwrap();
        // The field is painted, so the window tracks its focus.
        draw(cx, self.window);
        // The window's focus listeners activate in the next effect cycle.
        settle(cx);
        session
    }

    fn type_text(&self, cx: &mut TestAppContext, text: &str) {
        self.window
            .update(cx, |tree, _, cx| tree.edit_insert_text(text, cx))
            .unwrap();
    }

    fn press(&self, cx: &mut TestAppContext, key: &str) {
        press_window(self, cx, key);
    }

    fn text(&self, cx: &mut TestAppContext) -> Option<String> {
        self.window
            .update(cx, |tree, _, cx| tree.edit_text_for_test(cx))
            .unwrap()
    }

    fn drafts(&self, cx: &mut TestAppContext) -> usize {
        self.window
            .update(cx, |tree, _, _| {
                tree.visible_rows()
                    .iter()
                    .filter(|row| matches!(row, super::VisibleRow::Draft { .. }))
                    .count()
            })
            .unwrap()
    }
}

/// Paint the window, so it tracks the focus of what it shows.
fn draw(cx: &mut TestAppContext, window: gpui::WindowHandle<TreeView>) {
    cx.update_window(window.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    })
    .unwrap();
}

fn press_window(fixture: &EditFixture, cx: &mut TestAppContext, key: &str) {
    let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
    fixture
        .window
        .update(cx, |tree, _, cx| tree.key_down(&keystroke, cx))
        .unwrap();
    settle(cx);
}

fn outcome(session: &mut EditSession) -> Option<crate::app::transient::TransientOutcome> {
    session.completion.try_recv().ok()
}

#[gpui::test]
fn a_label_edit_replaces_the_selection_and_commits_on_enter(cx: &mut TestAppContext) {
    use crate::app::transient::TransientOutcome;
    let fixture = EditFixture::new(cx);
    let mut session = fixture
        .begin(
            cx,
            EditTarget::Label("f-b".into()),
            "name.txt",
            Some(0..4),
            false,
        )
        .unwrap();
    fixture.type_text(cx, "other");
    assert_eq!(fixture.text(cx).as_deref(), Some("other.txt"));
    assert!(outcome(&mut session).is_none());
    fixture.press(cx, "enter");
    assert_eq!(
        outcome(&mut session),
        Some(TransientOutcome::Input("other.txt".into(), None))
    );
    assert_eq!(fixture.text(cx), None);
}

#[gpui::test]
fn escape_dismisses_and_focus_loss_commits(cx: &mut TestAppContext) {
    use crate::app::transient::TransientOutcome;
    let fixture = EditFixture::new(cx);
    let mut session = fixture
        .begin(cx, EditTarget::Label("f-b".into()), "name", None, false)
        .unwrap();
    fixture.press(cx, "escape");
    assert_eq!(outcome(&mut session), Some(TransientOutcome::Dismissed));

    let mut session = fixture
        .begin(cx, EditTarget::Label("f-b".into()), "name", None, false)
        .unwrap();
    fixture.type_text(cx, "kept");
    fixture
        .window
        .update(cx, |tree, window, cx| tree.focus.focus(window, cx))
        .unwrap();
    draw(cx, fixture.window);
    settle(cx);
    assert_eq!(
        outcome(&mut session),
        Some(TransientOutcome::Input("kept".into(), None))
    );
}

#[gpui::test]
fn a_new_row_edit_expands_its_parent_and_an_empty_commit_dismisses(cx: &mut TestAppContext) {
    use crate::app::transient::TransientOutcome;
    let fixture = EditFixture::new(cx);
    let mut session = fixture
        .begin(
            cx,
            EditTarget::New {
                parent: "a".into(),
                icon: Some("file".into()),
            },
            "",
            None,
            false,
        )
        .unwrap();
    assert_eq!(fixture.drafts(cx), 1);
    fixture.answer(cx, Some("a"), &["f-existing"]);
    assert_eq!(fixture.drafts(cx), 1);
    fixture.press(cx, "enter");
    assert_eq!(outcome(&mut session), Some(TransientOutcome::Dismissed));
    assert_eq!(fixture.drafts(cx), 0);

    let mut session = fixture
        .begin(
            cx,
            EditTarget::New {
                parent: "a".into(),
                icon: None,
            },
            "",
            None,
            false,
        )
        .unwrap();
    fixture.type_text(cx, "a/b.txt");
    fixture.press(cx, "enter");
    assert_eq!(
        outcome(&mut session),
        Some(TransientOutcome::Input("a/b.txt".into(), None))
    );
}

#[gpui::test]
fn validation_blocks_the_commit_until_the_current_text_is_answered_clean(cx: &mut TestAppContext) {
    use crate::app::transient::TransientOutcome;
    let fixture = EditFixture::new(cx);
    let mut session = fixture
        .begin(
            cx,
            EditTarget::Label("f-b".into()),
            "name",
            Some(4..4),
            true,
        )
        .unwrap();
    // The initial value is published for validation.
    assert_eq!(session.changes.borrow_and_update().as_deref(), Some("name"));
    let answer = |cx: &mut TestAppContext, text: &str, message: Option<&str>| {
        fixture
            .window
            .update(cx, |tree, _, cx| {
                tree.set_edit_feedback(Some(text), message.map(str::to_owned), cx)
            })
            .unwrap();
    };

    // Enter before the answer waits for it.
    fixture.press(cx, "enter");
    assert!(outcome(&mut session).is_none());
    answer(cx, "name", Some("taken"));
    assert!(
        outcome(&mut session).is_none(),
        "a message blocks the commit"
    );
    let shown = fixture
        .window
        .update(cx, |tree, _, _| tree.edit_message_for_test())
        .unwrap();
    assert_eq!(shown.as_deref(), Some("taken"));

    // Typing changes the value, so the old answer no longer applies.
    fixture.type_text(cx, "2");
    assert_eq!(
        session.changes.borrow_and_update().as_deref(),
        Some("name2")
    );
    answer(cx, "name", None);
    fixture.press(cx, "enter");
    assert!(
        outcome(&mut session).is_none(),
        "an answer for older text is dropped"
    );
    answer(cx, "name2", None);
    assert_eq!(
        outcome(&mut session),
        Some(TransientOutcome::Input("name2".into(), None))
    );
}

#[gpui::test]
fn focus_loss_with_a_message_dismisses_and_a_vanished_row_ends_the_edit(cx: &mut TestAppContext) {
    use crate::app::transient::TransientOutcome;
    let fixture = EditFixture::new(cx);
    let mut session = fixture
        .begin(cx, EditTarget::Label("f-b".into()), "name", None, true)
        .unwrap();
    fixture
        .window
        .update(cx, |tree, _, cx| {
            tree.set_edit_feedback(Some("name"), Some("taken".into()), cx)
        })
        .unwrap();
    fixture
        .window
        .update(cx, |tree, window, cx| tree.focus.focus(window, cx))
        .unwrap();
    draw(cx, fixture.window);
    settle(cx);
    assert_eq!(outcome(&mut session), Some(TransientOutcome::Dismissed));

    let mut session = fixture
        .begin(cx, EditTarget::Label("f-b".into()), "name", None, false)
        .unwrap();
    fixture
        .window
        .update(cx, |tree, _, cx| {
            let generation = tree.children[&None].generation;
            assert!(tree.apply_response(
                response(fixture.registration, fixture.view, None, generation, vec![]),
                cx
            ));
        })
        .unwrap();
    assert_eq!(outcome(&mut session), Some(TransientOutcome::Dismissed));
    assert!(
        fixture
            .begin(cx, EditTarget::Label("missing".into()), "x", None, false)
            .is_none()
    );
}

impl EditFixture {
    /// Replace the root's children with `items`.
    fn load(&self, cx: &mut TestAppContext, items: Vec<TreeItem>) {
        self.window
            .update(cx, |tree, _, cx| {
                let generation = tree.children[&None].generation;
                assert!(tree.apply_response(
                    response(self.registration, self.view, None, generation, items),
                    cx
                ));
            })
            .unwrap();
        draw(cx, self.window);
    }

    fn row_height(&self, cx: &mut TestAppContext, index: usize) -> f32 {
        let mut visual = gpui::VisualTestContext::from_window(self.window.into(), cx);
        let bounds = visual
            .debug_bounds(Box::leak(
                format!("extension-tree-row-{index}").into_boxed_str(),
            ))
            .unwrap_or_else(|| panic!("row {index} is laid out"));
        f32::from(bounds.size.height)
    }
}

fn plain(id: &str) -> TreeItem {
    let mut row = item(id, id, TreeItemKind::Item, Vec::new());
    row.status_text = None;
    row.badge = None;
    row
}

fn detailed(id: &str, detail: &str, max_lines: Option<u8>) -> TreeItem {
    let mut row = plain(id);
    row.detail = Some(detail.into());
    row.detail_max_lines = max_lines;
    row
}

#[gpui::test]
fn rows_take_the_height_of_their_content(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let mut group = plain("g");
    group.kind = TreeItemKind::Group;
    fixture.load(
        cx,
        vec![
            plain("p"),
            detailed("one", "short", None),
            detailed("four", "a\nb\nc\nd", None),
            detailed("capped", "a\nb\nc\nd", Some(2)),
            group,
        ],
    );
    let heights = (0..5)
        .map(|index| fixture.row_height(cx, index))
        .collect::<Vec<_>>();
    // A row without detail keeps the plain height, a longer detail grows
    // its row, a line cap cuts it back, and a group title's row is just its
    // line, the room around it lying outside.
    assert_eq!(heights[0], crate::app::design_system::list::ROW_HEIGHT);
    assert!(heights[1] >= crate::app::design_system::list::TWO_LINE_ROW_HEIGHT);
    assert!(heights[2] > heights[1]);
    assert!(heights[3] > heights[1] && heights[3] < heights[2]);
    assert_eq!(
        heights[4],
        crate::app::design_system::list::GROUP_TITLE_LINE_HEIGHT
    );
}

#[gpui::test]
fn a_header_has_room_above_and_a_bold_group_shows_a_count_pill(cx: &mut TestAppContext) {
    use crate::app::design_system::list;
    let fixture = EditFixture::new(cx);
    let mut header = plain("h");
    header.header = true;
    let mut bold = plain("b");
    bold.kind = TreeItemKind::Group;
    bold.group_style = knot_protocol::TreeGroupStyle::Bold;
    bold.status_text = Some("3".into());
    let mut caps = bold.clone();
    caps.id = "c".into();
    caps.group_style = knot_protocol::TreeGroupStyle::Caps;
    fixture.load(cx, vec![plain("p"), header, bold, caps]);

    let first = fixture.bounds(cx, "extension-tree-row-0".into()).unwrap();
    let band = fixture.bounds(cx, "extension-tree-row-1".into()).unwrap();
    assert_eq!(
        f32::from(band.top() - first.bottom()),
        list::HEADER_SPACE_ABOVE
    );
    assert_eq!(fixture.row_height(cx, 1), list::ROW_HEIGHT);
    assert_eq!(fixture.row_height(cx, 2), list::GROUP_TITLE_LINE_HEIGHT);
    // Only the bold title draws its status text as a pill.
    assert!(
        fixture
            .bounds(cx, "extension-tree-count-2".into())
            .is_some()
    );
    assert!(
        fixture
            .bounds(cx, "extension-tree-count-3".into())
            .is_none()
    );
    let natural = fixture
        .window
        .update(cx, |tree, _, _| tree.natural_height(3))
        .unwrap();
    assert_eq!(
        natural,
        2. * list::ROW_HEIGHT
            + list::HEADER_SPACE_ABOVE
            + list::BOLD_GROUP_ROW_HEIGHT
            + list::ROW_INSET
    );

    // While its actions show, on a selected title, the count gives way.
    let mut acting = bold_with_action();
    acting.id = "a".into();
    fixture.load(cx, vec![acting]);
    assert!(
        fixture
            .bounds(cx, "extension-tree-count-0".into())
            .is_some()
    );
    fixture
        .window
        .update(cx, |tree, _, cx| assert!(tree.select_item("a", cx)))
        .unwrap();
    draw(cx, fixture.window);
    assert!(
        fixture
            .bounds(cx, "extension-tree-count-0".into())
            .is_none()
    );
}

fn bold_with_action() -> TreeItem {
    let mut group = item(
        "g",
        "Staged",
        TreeItemKind::Group,
        vec![TreeAction {
            label: "Unstage All".into(),
            command: "example.unstage".into(),
            arguments: CommandArgumentValue::Null,
            icon: None,
            menu_only: false,
            group: None,
            order: 0.0,
            show_on_hover: false,
            toggled: false,
        }],
    );
    group.group_style = knot_protocol::TreeGroupStyle::Bold;
    group.status_text = Some("1".into());
    group
}

#[gpui::test]
fn a_hover_only_action_stays_an_inline_action(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let mut row = plain("row");
    row.actions = vec![TreeAction {
        label: "Dismiss".into(),
        command: "example.dismiss".into(),
        arguments: CommandArgumentValue::Null,
        icon: None,
        menu_only: false,
        group: None,
        order: 0.0,
        show_on_hover: true,
        toggled: false,
    }];
    row.badge = Some("warning".into());
    let mut title = bold_with_action();
    title.actions[0].show_on_hover = true;
    fixture.load(cx, vec![row, title]);
    let badge = fixture.bounds(cx, "extension-tree-badge-0".into());
    assert!(badge.is_some());
    // Only its button's presence depends on the pointer, so keyboard action
    // navigation still reaches it.
    fixture
        .window
        .update(cx, |tree, _, _| {
            assert_eq!(tree.inline_actions_for_row("row").len(), 1);
        })
        .unwrap();
    let shown = |fixture: &EditFixture, cx: &mut TestAppContext, selector: &'static str| {
        fixture.bounds(cx, selector.into()).is_some()
    };
    // The button takes no room until the row is pointed at; a title's count
    // gives way to it.
    assert!(!shown(&fixture, cx, "extension-tree-action-0-0"));
    assert!(shown(&fixture, cx, "extension-tree-count-1"));
    for (id, over) in [("row", true), ("g", true), ("g", false)] {
        fixture
            .window
            .update(cx, |tree, _, cx| tree.set_hovered(id, over, cx))
            .unwrap();
        draw(cx, fixture.window);
        if id == "row" {
            assert!(shown(&fixture, cx, "extension-tree-action-0-0"));
            // The badge at the end keeps its place.
            assert_eq!(fixture.bounds(cx, "extension-tree-badge-0".into()), badge);
        } else if over {
            assert!(!shown(&fixture, cx, "extension-tree-action-0-0"));
            assert!(shown(&fixture, cx, "extension-tree-action-1-0"));
            assert!(!shown(&fixture, cx, "extension-tree-count-1"));
        } else {
            assert!(!shown(&fixture, cx, "extension-tree-action-1-0"));
            assert!(shown(&fixture, cx, "extension-tree-count-1"));
        }
    }
}

#[gpui::test]
fn a_description_follows_its_label(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let mut row = plain("row");
    row.description = Some("src".into());
    fixture.load(cx, vec![row]);
    let row = fixture.bounds(cx, "extension-tree-row-0".into()).unwrap();
    let description = fixture
        .bounds(cx, "extension-tree-description-0".into())
        .unwrap();
    assert!(
        f32::from(description.left() - row.left()) < 120.,
        "the description starts at {:?} in {row:?}",
        description.left()
    );
}

#[gpui::test]
fn reveal_scrolls_to_a_row_far_below_the_first_screen(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let rows = (0..300).map(|n| plain(&format!("r{n}"))).collect();
    fixture.load(cx, rows);
    fixture
        .window
        .update(cx, |tree, _, cx| tree.reveal(vec!["r250".into()], cx))
        .unwrap();
    draw(cx, fixture.window);
    fixture
        .window
        .update(cx, |tree, _, _| {
            assert_eq!(tree.selected_id_for_test().as_deref(), Some("r250"));
            let top = tree.list.logical_scroll_top().item_ix;
            assert!((200..=250).contains(&top), "scrolled to {top}");
        })
        .unwrap();
}

#[gpui::test]
fn rows_inserted_above_keep_the_scroll_position(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let rows = (0..300).map(|n| plain(&format!("r{n}"))).collect();
    fixture.load(cx, rows);
    fixture
        .window
        .update(cx, |tree, _, cx| tree.reveal(vec!["r250".into()], cx))
        .unwrap();
    draw(cx, fixture.window);
    let before = fixture
        .window
        .update(cx, |tree, _, _| tree.list.logical_scroll_top().item_ix)
        .unwrap();
    let mut rows = vec![plain("new")];
    rows.extend((0..300).map(|n| plain(&format!("r{n}"))));
    fixture.load(cx, rows);
    let after = fixture
        .window
        .update(cx, |tree, _, _| tree.list.logical_scroll_top().item_ix)
        .unwrap();
    assert_eq!(after, before + 1);
}

#[gpui::test]
fn inline_actions_of_a_row_with_detail_sit_under_its_text(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let action = |show_on_hover| TreeAction {
        label: "Open".into(),
        command: "example.open".into(),
        arguments: CommandArgumentValue::Null,
        icon: None,
        menu_only: false,
        group: None,
        order: 0.0,
        show_on_hover,
        toggled: false,
    };
    let mut with_button = detailed("with", "text", None);
    with_button.actions = vec![action(false)];
    let mut hover_only = detailed("hover", "text", None);
    hover_only.actions = vec![action(true)];
    let mut plain_button = plain("plain");
    plain_button.actions = vec![action(false)];
    fixture.load(
        cx,
        vec![
            detailed("bare", "text", None),
            with_button,
            hover_only,
            plain_button,
        ],
    );
    let bare = fixture.row_height(cx, 0);
    // A button under the text makes its row taller; a hover-only one stays at
    // the top right, and a row without detail keeps its single line.
    assert!(fixture.row_height(cx, 1) > bare);
    assert_eq!(fixture.row_height(cx, 2), bare);
    assert_eq!(
        fixture.row_height(cx, 3),
        crate::app::design_system::list::ROW_HEIGHT
    );
}

/// Rows `dir` and `dir2` are drop targets, `f-a` and `dir` can be dragged,
/// and `f-b` does neither.
struct DragFixture {
    fixture: EditFixture,
    commands: CommandLog,
    _subscriber: gpui::Entity<EventSubscriber>,
}

impl DragFixture {
    const ROWS: [&'static str; 4] = ["dir", "f-a", "f-b", "dir2"];

    fn new(cx: &mut TestAppContext) -> Self {
        let fixture = EditFixture::new(cx);
        let tree = fixture.window.root(cx).unwrap();
        let (commands, subscriber) = subscribe_commands(cx, &tree);
        fixture
            .window
            .update(cx, |tree, _, _| {
                tree.set_drop_command(Some("example.drop".into()));
            })
            .unwrap();
        let mut rows = Vec::new();
        for id in Self::ROWS {
            let mut row = plain(id);
            row.arguments = CommandArgumentValue::String(format!("args-{id}"));
            row.draggable = matches!(id, "dir" | "f-a");
            row.drop_target = id.starts_with("dir");
            if id.starts_with("dir") {
                row.collapsible_state = TreeCollapsibleState::Collapsed;
            }
            rows.push(row);
        }
        fixture.load(cx, rows);
        Self {
            fixture,
            commands,
            _subscriber: subscriber,
        }
    }

    fn center(&self, cx: &mut TestAppContext, index: usize) -> gpui::Point<gpui::Pixels> {
        let mut visual = gpui::VisualTestContext::from_window(self.fixture.window.into(), cx);
        visual
            .debug_bounds(Box::leak(
                format!("extension-tree-row-{index}").into_boxed_str(),
            ))
            .unwrap_or_else(|| panic!("row {index} is laid out"))
            .center()
    }

    fn mouse(
        &self,
        cx: &mut TestAppContext,
        action: fn(&mut gpui::VisualTestContext, gpui::Point<gpui::Pixels>, gpui::Modifiers),
        at: gpui::Point<gpui::Pixels>,
        modifiers: gpui::Modifiers,
    ) {
        let mut visual = gpui::VisualTestContext::from_window(self.fixture.window.into(), cx);
        action(&mut visual, at, modifiers);
        drop(visual);
        draw(cx, self.fixture.window);
    }

    fn press(&self, cx: &mut TestAppContext, row: usize) -> gpui::Point<gpui::Pixels> {
        let at = self.center(cx, row);
        self.mouse(
            cx,
            |cx, at, modifiers| cx.simulate_mouse_down(at, gpui::MouseButton::Left, modifiers),
            at,
            gpui::Modifiers::default(),
        );
        at
    }

    fn move_to(
        &self,
        cx: &mut TestAppContext,
        at: gpui::Point<gpui::Pixels>,
        modifiers: gpui::Modifiers,
    ) {
        self.mouse(
            cx,
            |cx, at, modifiers| cx.simulate_mouse_move(at, gpui::MouseButton::Left, modifiers),
            at,
            modifiers,
        );
    }

    fn release(
        &self,
        cx: &mut TestAppContext,
        at: gpui::Point<gpui::Pixels>,
        modifiers: gpui::Modifiers,
    ) {
        self.mouse(
            cx,
            |cx, at, modifiers| cx.simulate_mouse_up(at, gpui::MouseButton::Left, modifiers),
            at,
            modifiers,
        );
    }

    /// Drag row `from` over row `to` and let go.
    fn drag(&self, cx: &mut TestAppContext, from: usize, to: usize, modifiers: gpui::Modifiers) {
        let start = self.press(cx, from);
        self.move_to(
            cx,
            start + gpui::point(gpui::px(12.), gpui::px(0.)),
            modifiers,
        );
        let end = self.center(cx, to);
        self.move_to(cx, end, modifiers);
        self.release(cx, end, modifiers);
        settle(cx);
    }

    fn dragging(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| cx.has_active_drag())
    }
}

fn drop_arguments(source: &str, target: &str, copy: bool) -> CommandArgumentValue {
    let row = |id: &str| {
        CommandArgumentValue::Object(
            [
                ("id".to_owned(), CommandArgumentValue::String(id.to_owned())),
                (
                    "arguments".to_owned(),
                    CommandArgumentValue::String(format!("args-{id}")),
                ),
            ]
            .into(),
        )
    };
    CommandArgumentValue::Object(
        [
            ("source".to_owned(), row(source)),
            ("target".to_owned(), row(target)),
            ("copy".to_owned(), CommandArgumentValue::Boolean(copy)),
        ]
        .into(),
    )
}

#[gpui::test]
fn dropping_a_row_on_a_target_runs_the_drop_command(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    drag.drag(cx, 1, 0, gpui::Modifiers::default());
    assert_eq!(
        *drag.commands.borrow(),
        [(
            "example.drop".to_owned(),
            drop_arguments("f-a", "dir", false)
        )]
    );
    assert!(!drag.dragging(cx));
}

#[gpui::test]
fn holding_option_at_the_drop_asks_for_a_copy(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    let option = gpui::Modifiers {
        alt: true,
        ..Default::default()
    };
    drag.drag(cx, 1, 3, option);
    assert_eq!(
        *drag.commands.borrow(),
        [(
            "example.drop".to_owned(),
            drop_arguments("f-a", "dir2", true)
        )]
    );
}

#[gpui::test]
fn a_drop_on_the_source_or_a_row_that_is_no_target_does_nothing(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    // Onto itself, onto a plain row, and onto a row without a drop target.
    drag.drag(cx, 0, 0, gpui::Modifiers::default());
    drag.drag(cx, 1, 2, gpui::Modifiers::default());
    drag.drag(cx, 1, 1, gpui::Modifiers::default());
    assert!(drag.commands.borrow().is_empty());
}

#[gpui::test]
fn a_row_that_is_not_draggable_does_not_start_a_drag(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    // `f-b` carries no payload, and `dir2` is only a target.
    for row in [2, 3] {
        let start = drag.press(cx, row);
        drag.move_to(
            cx,
            start + gpui::point(gpui::px(12.), gpui::px(0.)),
            gpui::Modifiers::default(),
        );
        assert!(!drag.dragging(cx));
        drag.release(cx, start, gpui::Modifiers::default());
    }
}

#[gpui::test]
fn a_drag_starts_only_past_the_pointer_threshold(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    let start = drag.press(cx, 1);
    drag.move_to(
        cx,
        start + gpui::point(gpui::px(1.), gpui::px(0.)),
        gpui::Modifiers::default(),
    );
    assert!(!drag.dragging(cx));
    drag.move_to(
        cx,
        start + gpui::point(gpui::px(12.), gpui::px(0.)),
        gpui::Modifiers::default(),
    );
    assert!(drag.dragging(cx));
    drag.release(cx, start, gpui::Modifiers::default());
}

#[gpui::test]
fn escape_cancels_a_drag(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    let start = drag.press(cx, 1);
    drag.move_to(
        cx,
        start + gpui::point(gpui::px(12.), gpui::px(0.)),
        gpui::Modifiers::default(),
    );
    assert!(drag.dragging(cx));
    let mut visual = gpui::VisualTestContext::from_window(drag.fixture.window.into(), cx);
    visual.simulate_keystrokes("escape");
    drop(visual);
    assert!(!drag.dragging(cx));
    let end = drag.center(cx, 0);
    drag.release(cx, end, gpui::Modifiers::default());
    assert!(drag.commands.borrow().is_empty());
}

#[gpui::test]
fn resting_on_a_collapsed_target_expands_it(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    let start = drag.press(cx, 1);
    drag.move_to(
        cx,
        start + gpui::point(gpui::px(12.), gpui::px(0.)),
        gpui::Modifiers::default(),
    );
    let target = drag.center(cx, 0);
    drag.move_to(cx, target, gpui::Modifiers::default());
    let expanded = |cx: &mut TestAppContext| {
        drag.fixture
            .window
            .update(cx, |tree, _, _| tree.expanded.contains("dir"))
            .unwrap()
    };
    cx.executor().advance_clock(super::drag::EXPAND_DELAY / 2);
    assert!(!expanded(cx));
    cx.executor().advance_clock(super::drag::EXPAND_DELAY);
    settle(cx);
    assert!(expanded(cx));
    drag.release(cx, target, gpui::Modifiers::default());
}

#[gpui::test]
fn moving_on_before_the_delay_does_not_expand_the_target(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    let start = drag.press(cx, 1);
    drag.move_to(
        cx,
        start + gpui::point(gpui::px(12.), gpui::px(0.)),
        gpui::Modifiers::default(),
    );
    let target = drag.center(cx, 0);
    drag.move_to(cx, target, gpui::Modifiers::default());
    cx.executor().advance_clock(super::drag::EXPAND_DELAY / 2);
    let elsewhere = drag.center(cx, 3);
    drag.move_to(cx, elsewhere, gpui::Modifiers::default());
    drag.move_to(cx, target, gpui::Modifiers::default());
    cx.executor()
        .advance_clock(super::drag::EXPAND_DELAY * 3 / 4);
    settle(cx);
    let expanded = drag
        .fixture
        .window
        .update(cx, |tree, _, _| tree.expanded.contains("dir"))
        .unwrap();
    assert!(!expanded);
    drag.release(cx, target, gpui::Modifiers::default());
}

#[gpui::test]
fn a_drag_near_the_bottom_edge_scrolls_the_list(cx: &mut TestAppContext) {
    let drag = DragFixture::new(cx);
    let mut rows = (0..300)
        .map(|n| plain(&format!("r{n}")))
        .collect::<Vec<_>>();
    rows[0].draggable = true;
    drag.fixture.load(cx, rows);
    let start = drag.press(cx, 0);
    drag.move_to(
        cx,
        start + gpui::point(gpui::px(12.), gpui::px(0.)),
        gpui::Modifiers::default(),
    );
    let top = |cx: &mut TestAppContext| {
        drag.fixture
            .window
            .update(cx, |tree, _, _| tree.list.logical_scroll_top().item_ix)
            .unwrap()
    };
    assert_eq!(top(cx), 0);
    let bottom = cx.update(|cx| {
        let window = drag.fixture.window;
        window
            .update(cx, |tree, _, _| tree.list.viewport_bounds().bottom())
            .unwrap()
    });
    drag.move_to(
        cx,
        gpui::point(start.x, bottom - gpui::px(4.)),
        gpui::Modifiers::default(),
    );
    for _ in 0..10 {
        cx.executor().advance_clock(super::drag::EDGE_TICK);
        settle(cx);
    }
    assert!(top(cx) > 0);
    // Letting go ends the scrolling.
    drag.release(cx, start, gpui::Modifiers::default());
    let settled = top(cx);
    cx.executor().advance_clock(super::drag::EDGE_TICK * 5);
    settle(cx);
    assert_eq!(top(cx), settled);
}

impl EditFixture {
    fn bounds(
        &self,
        cx: &mut TestAppContext,
        selector: String,
    ) -> Option<gpui::Bounds<gpui::Pixels>> {
        let mut visual = gpui::VisualTestContext::from_window(self.window.into(), cx);
        visual.debug_bounds(Box::leak(selector.into_boxed_str()))
    }
}

fn keyed(id: &str, key: &str) -> TreeItem {
    let mut row = plain(id);
    row.keys = Some(key.into());
    row
}

#[gpui::test]
fn a_rows_keys_draw_as_one_chip_each(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    fixture.load(cx, vec![keyed("p", "⇧⌘P"), keyed("k", "⌘K →"), plain("x")]);

    // One chip per key, left to right, inside the row's right edge.
    let chips = |fixture: &EditFixture, cx: &mut TestAppContext, row: usize| {
        (0..)
            .map_while(|key| fixture.bounds(cx, format!("extension-tree-keycap-{row}-{key}")))
            .collect::<Vec<_>>()
    };
    let first = chips(&fixture, cx, 0);
    assert_eq!(first.len(), 3);
    assert_eq!(chips(&fixture, cx, 1).len(), 3);
    assert!(chips(&fixture, cx, 2).is_empty());
    assert!(
        first
            .windows(2)
            .all(|pair| pair[0].right() <= pair[1].left())
    );
    let row = fixture
        .bounds(cx, "extension-tree-row-0".into())
        .expect("row 0 is laid out");
    assert!(first[2].right() <= row.right());
    assert!(first.iter().all(|chip| chip.size.height < row.size.height));
}

#[gpui::test]
fn a_groups_rows_line_up_with_its_title(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let group = |id: &str| {
        let mut group = plain(id);
        group.kind = TreeItemKind::Group;
        group
    };
    let mut bold = group("b");
    bold.group_style = knot_protocol::TreeGroupStyle::Bold;
    fixture.load(cx, vec![group("g"), group("h"), bold]);
    fixture.answer(cx, Some("g"), &["f-one"]);
    fixture.answer(cx, Some("h"), &["f-two", "three"]);
    fixture.answer(cx, Some("b"), &["f-four"]);
    let rows = fixture
        .window
        .update(cx, |tree, _, _| {
            tree.visible_rows()
                .iter()
                .filter_map(|row| match row {
                    super::VisibleRow::Item {
                        item,
                        depth,
                        arrow_slot,
                        ..
                    } => Some((item.id.clone(), *depth, *arrow_slot)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .unwrap();
    // A group's rows take its depth; they keep the arrow slot only beside a
    // sibling that can expand. A bold title's rows nest under it.
    let row = |id: &str, slot: bool| (id.to_owned(), 0, slot);
    assert_eq!(
        rows[1..],
        [
            row("f-one", false),
            row("h", false),
            row("f-two", true),
            row("three", true),
            row("b", false),
            ("f-four".to_owned(), 1, true),
        ]
    );
}

#[test]
fn label_pieces_style_their_ranges_under_the_typeahead_matches() {
    use crate::app::convert::ThemePaint as _;
    use crate::app::theme::color;
    use knot_model::theme::Theme;
    use knot_protocol::{FontFace, StyledRange, TextStyle};

    let theme = Theme::defaults(
        knot_model::theme::Appearance::Dark,
        &knot_model::theme::native_color_definitions(),
    );
    let mut row = plain("r");
    row.label = "fix tag".into();
    row.label_styles = vec![StyledRange {
        range: 4..7,
        style: TextStyle {
            color: Some(color::TEXT_ACCENT.into()),
            font: FontFace {
                weight: None,
                italic: true,
            },
            underline: false,
            strikethrough: false,
        },
    }];
    let accent = theme.paint_color(color::TEXT_ACCENT);
    let matched = theme.paint_color(color::LIST_MATCH_FOREGROUND);
    let spans = |matches: &[std::ops::Range<usize>], selected| {
        super::label_highlights(&row, matches, selected, &theme)
            .into_iter()
            .map(|(range, style)| (range, style.color, style.font_weight, style.font_style))
            .collect::<Vec<_>>()
    };
    let italic = Some(gpui::FontStyle::Italic);
    let bold = Some(gpui::FontWeight::BOLD);
    assert_eq!(spans(&[], false), [(4..7, Some(accent), None, italic)]);
    // A match draws over a piece and keeps the piece's slant.
    assert_eq!(
        spans(&[std::ops::Range { start: 2, end: 5 }], false),
        [
            (2..4, Some(matched), bold, None),
            (4..5, Some(matched), bold, italic),
            (5..7, Some(accent), None, italic),
        ]
    );
    // A selected row keeps the font and drops the color.
    assert_eq!(spans(&[], true), [(4..7, None, None, italic)]);
}

#[test]
fn menu_actions_group_alphabetically_then_by_order_with_ungrouped_last() {
    let action = |label: &str, group: Option<&str>, order| TreeAction {
        label: label.into(),
        command: "example.run".into(),
        arguments: CommandArgumentValue::Null,
        icon: None,
        menu_only: true,
        group: group.map(str::to_owned),
        order,
        show_on_hover: false,
        toggled: false,
    };
    let groups = super::menu_groups(vec![
        action("Loose", None, 0.0),
        action("Delete", Some("z"), 0.0),
        action("Rename", Some("a"), 2.0),
        action("Open", Some("a"), 1.0),
    ]);
    let labels = groups
        .iter()
        .map(|group| group.iter().map(|a| a.label.as_str()).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    assert_eq!(
        labels,
        vec![vec!["Open", "Rename"], vec!["Delete"], vec!["Loose"]]
    );
}

fn pills(texts: &[&str]) -> Vec<knot_protocol::PickerBadge> {
    texts
        .iter()
        .map(|text| knot_protocol::PickerBadge {
            text: (*text).into(),
            color: "project.color1".into(),
        })
        .collect()
}

#[gpui::test]
fn pills_take_the_icon_slot_or_follow_the_status_text(cx: &mut TestAppContext) {
    let fixture = EditFixture::new(cx);
    let mut bare = plain("bare");
    bare.description = Some("note".into());
    bare.pills = pills(&["AB", "origin/main"]);
    let mut iconic = plain("iconic");
    iconic.icon = Some("folder".into());
    iconic.status_text = Some("3".into());
    iconic.badge = Some("warning".into());
    iconic.pills = pills(&["CD"]);
    fixture.load(cx, vec![bare, iconic]);
    let bounds = |cx: &mut TestAppContext, selector: &str| {
        fixture.bounds(cx, selector.into()).expect(selector)
    };
    let initials = bounds(cx, "extension-tree-pill-0-0");
    let long = bounds(cx, "extension-tree-pill-0-1");
    let description = bounds(cx, "extension-tree-description-0");
    // Initials keep one width, and a longer text gets the room it needs.
    assert_eq!(
        f32::from(initials.size.width),
        crate::app::design_system::pill::WIDTH
    );
    assert!(long.size.width > initials.size.width);
    assert!(initials.right() < long.left() && long.right() <= description.left());
    // Beside an icon the pill comes after the label, ahead of the dot.
    let trailing = bounds(cx, "extension-tree-pill-1-0");
    let dot = bounds(cx, "extension-tree-badge-1");
    assert!(trailing.right() <= dot.left());
    assert!(trailing.left() > initials.right());
}

fn graph(lane: u16, above: &[(u16, u16)], below: &[(u16, u16)]) -> knot_protocol::TreeGraph {
    let lines = |lines: &[(u16, u16)]| {
        lines
            .iter()
            .map(|&(from, to)| knot_protocol::TreeGraphLine {
                from,
                to,
                color: "graph.color0".into(),
            })
            .collect()
    };
    knot_protocol::TreeGraph {
        dot: knot_protocol::TreeGraphDot {
            lane,
            color: "graph.color0".into(),
        },
        above: lines(above),
        below: lines(below),
    }
}

#[gpui::test]
fn cells_line_up_at_every_width_and_shrink_before_the_rest(cx: &mut TestAppContext) {
    use crate::app::design_system::list;
    use gpui::{px, size};

    let fixture = EditFixture::new(cx);
    let cells = || vec!["Ada Lovelace".to_owned(), "yesterday".to_owned()];
    let mut short = plain("short");
    short.cells = cells();
    // Neither long content, a graph, pills, nor a nested or missing cell
    // moves the columns.
    let mut long = plain("long");
    long.label = "a long subject ".repeat(20);
    long.graph = Some(graph(1, &[(0, 0), (1, 1)], &[(1, 0)]));
    long.pills = pills(&["main", "origin/main"]);
    long.badge = Some("warning".into());
    long.cells = cells();
    let mut partial = plain("partial");
    partial.cells = vec!["Ada Lovelace".into()];
    fixture
        .window
        .update(cx, |tree, _, cx| tree.set_columns(vec![120., 80.], cx))
        .unwrap();
    fixture.load(cx, vec![short, long, partial, plain("none")]);
    fixture
        .window
        .update(cx, |tree, _, cx| assert!(tree.select_item("long", cx)))
        .unwrap();

    let mut widths = Vec::new();
    for window_width in [800., 360., 200.] {
        gpui::VisualTestContext::from_window(fixture.window.into(), cx)
            .simulate_resize(size(px(window_width), px(300.)));
        draw(cx, fixture.window);
        let cell = |cx: &mut TestAppContext, row: usize, column: usize| {
            fixture
                .bounds(cx, format!("extension-tree-cell-{row}-{column}"))
                .unwrap()
        };
        for column in 0..2 {
            let first = cell(cx, 0, column);
            for row in 1..3 {
                let other = cell(cx, row, column);
                assert_eq!(
                    (first.left(), first.right()),
                    (other.left(), other.right()),
                    "row {row} column {column} at {window_width}"
                );
            }
        }
        let row = fixture.bounds(cx, "extension-tree-row-0".into()).unwrap();
        let (first, last) = (cell(cx, 0, 0), cell(cx, 0, 1));
        assert!(last.right() <= row.right());
        widths.push((
            f32::from(first.size.width),
            f32::from(last.size.width),
            f32::from(first.left() - row.left()),
        ));
    }
    assert_eq!((widths[0].0, widths[0].1), (120., 80.));
    // The columns shrink while the rest of the row keeps its room.
    assert!(widths[1].0 < 120. && widths[1].1 < 80.);
    assert!(widths[1].2 >= list::CELLS_CONTENT_WIDTH - 1.);
    assert!(widths[2].0 < widths[1].0);
    assert!(
        fixture
            .bounds(cx, "extension-tree-cell-3-0".into())
            .is_none()
    );
}

#[gpui::test]
fn a_graph_takes_room_before_the_row_and_joins_its_neighbours(cx: &mut TestAppContext) {
    use crate::app::design_system::graph::LANE_WIDTH;

    let fixture = EditFixture::new(cx);
    let mut rows = Vec::new();
    for (id, lane) in [("one", 0), ("two", 1), ("three", 40)] {
        let mut row = plain(id);
        row.pills = pills(&["AB"]);
        row.graph = Some(graph(lane, &[(0, 0)], &[(0, 0)]));
        rows.push(row);
    }
    fixture.load(cx, rows);
    let bounds = |cx: &mut TestAppContext, selector: String| fixture.bounds(cx, selector).unwrap();
    let graphs = [0, 1, 2].map(|row| bounds(cx, format!("extension-tree-graph-{row}")));
    assert_eq!(f32::from(graphs[0].size.width), LANE_WIDTH);
    assert_eq!(f32::from(graphs[1].size.width), 2. * LANE_WIDTH);
    for (row, graph) in graphs.iter().enumerate() {
        assert_eq!(graph.left(), graphs[0].left());
        assert!(graph.right() <= bounds(cx, format!("extension-tree-pill-{row}-0")).left());
    }
    assert_eq!(graphs[0].bottom(), graphs[1].top());
    assert_eq!(graphs[1].bottom(), graphs[2].top());
}

/// The requests a tree emits, as `(parent, after, count)`.
type RequestLog = Rc<RefCell<Vec<(Option<String>, Option<String>, usize)>>>;

fn rows(range: std::ops::Range<usize>) -> Vec<TreeItem> {
    range.map(|n| plain(&format!("r{n}"))).collect()
}

/// A tree in a window whose requests are logged and answered in pages.
struct PagedFixture {
    inner: EditFixture,
    requests: RequestLog,
    _subscription: Subscription,
}

impl PagedFixture {
    /// The root's first page, of 100 rows, is loaded.
    fn new(cx: &mut TestAppContext) -> Self {
        let inner = EditFixture::new(cx);
        let requests = RequestLog::default();
        let log = requests.clone();
        let subscription = inner
            .window
            .update(cx, |_, _, cx| {
                cx.subscribe(&cx.entity(), move |_, _, event: &TreeViewEvent, _| {
                    if let TreeViewEvent::RequestChildren { request, .. } = event {
                        log.borrow_mut().push((
                            request.parent_id.clone(),
                            request.after.clone(),
                            request.count,
                        ));
                    }
                })
            })
            .unwrap();
        let fixture = Self {
            inner,
            requests,
            _subscription: subscription,
        };
        fixture.invalidate(cx);
        fixture.requests.borrow_mut().clear();
        fixture.answer(cx, rows(0..100), true);
        fixture
    }

    fn read<T>(&self, cx: &mut TestAppContext, read: impl FnOnce(&mut TreeView) -> T) -> T {
        self.inner
            .window
            .update(cx, |tree, _, _| read(tree))
            .unwrap()
    }

    fn invalidate(&self, cx: &mut TestAppContext) {
        self.inner
            .window
            .update(cx, |tree, _, cx| tree.refresh_root(cx))
            .unwrap();
    }

    /// Answer the root's current request, and draw.
    fn answer(&self, cx: &mut TestAppContext, items: Vec<TreeItem>, more: bool) {
        let generation = self.read(cx, |tree| tree.root_generation());
        assert!(self.answer_to(cx, None, generation, Ok(TreeChildrenPage { items, more })));
    }

    fn fail(&self, cx: &mut TestAppContext) {
        let generation = self.read(cx, |tree| tree.root_generation());
        let error = TreeProviderError {
            message: "boom".into(),
        };
        assert!(self.answer_to(cx, None, generation, Err(error)));
    }

    fn answer_to(
        &self,
        cx: &mut TestAppContext,
        parent: Option<&str>,
        generation: u64,
        result: Result<TreeChildrenPage, TreeProviderError>,
    ) -> bool {
        let applied = self
            .inner
            .window
            .update(cx, |tree, _, cx| {
                tree.apply_response(
                    TreeChildrenResponse {
                        registration: self.inner.registration,
                        window: "1".into(),
                        view: self.inner.view,
                        parent_id: parent.map(str::to_owned),
                        generation,
                        result,
                    },
                    cx,
                )
            })
            .unwrap();
        self.draw(cx);
        applied
    }

    fn draw(&self, cx: &mut TestAppContext) {
        draw(cx, self.inner.window);
        settle(cx);
    }

    /// Press a key in the tree and draw; false when the tree leaves it.
    fn press(&self, cx: &mut TestAppContext, key: &str) -> bool {
        let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
        let taken = self
            .inner
            .window
            .update(cx, |tree, _, cx| tree.key_down(&keystroke, cx))
            .unwrap();
        self.draw(cx);
        taken
    }

    fn reveal(&self, cx: &mut TestAppContext, id: &str) {
        self.inner
            .window
            .update(cx, |tree, _, cx| tree.reveal(vec![id.into()], cx))
            .unwrap();
        self.draw(cx);
    }

    fn requested(&self) -> Vec<(Option<String>, Option<String>, usize)> {
        self.requests.take()
    }

    fn selected(&self, cx: &mut TestAppContext) -> Option<String> {
        self.read(cx, |tree| tree.selected_id_for_test())
    }

    /// The ID of the row at the top of the screen, and how far it is
    /// scrolled off.
    fn top(&self, cx: &mut TestAppContext) -> (String, f32) {
        self.read(cx, |tree| {
            let top = tree.list.logical_scroll_top();
            let id = tree.visible_rows().item(top.item_ix).unwrap().id.clone();
            (id, f32::from(top.offset_in_item))
        })
    }

    /// Whether the selected row was painted within the list.
    fn selection_shows(&self, cx: &mut TestAppContext) -> bool {
        self.read(cx, |tree| {
            let view = tree.list.viewport_bounds();
            tree.selected_row_bounds().is_some_and(|(_, bounds)| {
                bounds.top() >= view.top() && bounds.bottom() <= view.bottom() + gpui::px(1.)
            })
        })
    }

    fn count(&self, cx: &mut TestAppContext) -> usize {
        self.read(cx, |tree| tree.children[&None].items.len())
    }
}

#[gpui::test]
fn the_end_of_the_loaded_rows_asks_for_the_next_page_once(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.invalidate(cx);
    fixture.requested();
    fixture.answer(cx, rows(0..300), true);
    assert_eq!(fixture.requested(), [], "the end is far below the screen");
    fixture.reveal(cx, "r260");
    let next = (None, Some("r299".to_owned()), 0);
    assert_eq!(fixture.requested(), [next]);
    fixture.draw(cx);
    assert_eq!(fixture.requested(), [], "one request at a time");

    // The provider's rows moved, so the page repeats one.
    let top = fixture.top(cx);
    fixture.answer(cx, rows(299..500), true);
    assert_eq!(fixture.count(cx), 500);
    assert_eq!(fixture.top(cx), top, "rows after the screen move nothing");
    assert_eq!(fixture.requested(), []);

    fixture.reveal(cx, "r499");
    assert_eq!(fixture.requested(), [(None, Some("r499".to_owned()), 0)]);
    fixture.answer(cx, rows(500..510), false);
    fixture.reveal(cx, "r509");
    assert_eq!(fixture.requested(), [], "the last page ends the rows");
    let last = fixture.read(cx, |tree| tree.visible_rows().len());
    assert_eq!(last, 510, "nothing follows the rows");
}

#[gpui::test]
fn a_page_without_a_new_row_is_the_last(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.reveal(cx, "r99");
    fixture.requested();
    fixture.answer(cx, rows(98..100), true);
    fixture.draw(cx);
    assert_eq!(fixture.requested(), []);
    assert_eq!(fixture.count(cx), 100);
}

#[gpui::test]
fn a_page_that_arrives_after_an_invalidation_is_dropped(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.reveal(cx, "r99");
    let page = fixture.read(cx, |tree| tree.root_generation());
    fixture.requested();
    fixture.invalidate(cx);
    assert_eq!(fixture.requested(), [(None, None, 100)]);
    let late = TreeChildrenPage {
        items: rows(100..150),
        more: true,
    };
    assert!(!fixture.answer_to(cx, None, page, Ok(late)));
    assert_eq!(fixture.count(cx), 100);
    // The refresh comes in, and the end asks again.
    fixture.answer(cx, rows(0..100), true);
    assert_eq!(fixture.requested(), [(None, Some("r99".to_owned()), 0)]);
}

#[gpui::test]
fn a_failed_page_keeps_the_rows_and_loads_again_on_retry(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    assert!(fixture.press(cx, "end"));
    let next = (None, Some("r99".to_owned()), 0);
    assert_eq!(fixture.requested(), std::slice::from_ref(&next));
    assert!(fixture.press(cx, "down"), "more rows are on their way");
    assert_eq!(fixture.requested(), []);
    fixture.fail(cx);
    fixture.draw(cx);
    assert_eq!(fixture.count(cx), 100);
    assert_eq!(fixture.requested(), [], "a failure does not repeat itself");

    let mut visual = gpui::VisualTestContext::from_window(fixture.inner.window.into(), cx);
    let button = visual
        .debug_bounds("extension-tree-retry-100")
        .expect("the failure offers a retry");
    visual.simulate_click(button.center(), gpui::Modifiers::default());
    assert_eq!(fixture.requested(), std::slice::from_ref(&next));
    fixture.fail(cx);
    assert!(fixture.press(cx, "down"), "Down retries too");
    assert_eq!(fixture.requested(), [next]);
    fixture.answer(cx, rows(100..101), false);
    assert!(fixture.press(cx, "down"));
    assert_eq!(fixture.selected(cx).as_deref(), Some("r100"));
    assert!(!fixture.press(cx, "down"), "past the last row");
}

#[gpui::test]
fn a_failure_with_a_stack_takes_one_line_clear_of_the_graph(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.invalidate(cx);
    let mut row = plain("r0");
    row.graph = Some(graph(1, &[(0, 0)], &[(0, 0)]));
    fixture.answer(cx, vec![row], true);
    let error = TreeProviderError {
        message: "Error: boom\n    at getChildren (file:///a.js)\n    at b".into(),
    };
    let generation = fixture.read(cx, |tree| tree.root_generation());
    assert!(fixture.answer_to(cx, None, generation, Err(error)));
    let rows = fixture.read(cx, |tree| tree.visible_rows());
    let Some(super::VisibleRow::End {
        error: Some(text), ..
    }) = rows.last()
    else {
        panic!("the rows end with the failure");
    };
    assert_eq!(text.as_ref(), "Couldn't load more: boom");

    let mut visual = gpui::VisualTestContext::from_window(fixture.inner.window.into(), cx);
    let mut bounds = |name| visual.debug_bounds(name).unwrap();
    let row = bounds("extension-tree-status-1");
    let text = bounds("extension-tree-status-text-1");
    let retry = bounds("extension-tree-retry-1");
    assert!(text.top() >= row.top() && text.bottom() <= row.bottom());
    assert!(text.left() >= bounds("extension-tree-graph-0").right());
    assert!(retry.left() - text.right() < gpui::px(10.), "Retry follows");
}

#[gpui::test]
fn a_refresh_keeps_the_scroll_position_and_the_selection(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.reveal(cx, "r30");
    fixture.read(cx, |tree| tree.list.scroll_by(gpui::px(5.)));
    fixture.draw(cx);
    let top = fixture.top(cx);
    assert_eq!(top.0, "r28");
    fixture.invalidate(cx);
    // As many rows as before: a new first one pushes the last one out.
    let mut items = vec![plain("new")];
    items.extend(rows(0..99));
    fixture.answer(cx, items, true);
    assert_eq!(fixture.top(cx), top);
    assert_eq!(fixture.selected(cx).as_deref(), Some("r30"));

    // The row at the top is gone, so the one after it takes its place.
    fixture.invalidate(cx);
    let mut items = rows(5..28);
    items.extend(rows(29..101));
    fixture.answer(cx, items, true);
    assert_eq!(fixture.top(cx), ("r29".to_owned(), 0.));
}

#[gpui::test]
fn a_tree_at_its_top_shows_the_rows_that_arrive_there(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    // Scrolling away and back leaves the list with a position of its own.
    fixture.press(cx, "end");
    fixture.press(cx, "home");
    assert_eq!(fixture.top(cx).0, "r0");
    fixture.invalidate(cx);
    let mut items = vec![plain("new")];
    items.extend(rows(0..100));
    fixture.answer(cx, items, true);
    assert_eq!(fixture.top(cx), ("new".to_owned(), 0.));
}

#[gpui::test]
fn end_search_and_reveal_reach_any_loaded_row(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.reveal(cx, "r99");
    fixture.answer(cx, rows(100..1000), false);
    fixture.press(cx, "home");
    assert_eq!(fixture.top(cx).0, "r0");

    assert!(fixture.press(cx, "end"));
    assert_eq!(fixture.selected(cx).as_deref(), Some("r999"));
    assert!(fixture.selection_shows(cx));
    assert!(fixture.press(cx, "home"));
    assert_eq!(fixture.selected(cx).as_deref(), Some("r0"));
    assert!(fixture.selection_shows(cx));

    for key in ["7", "7", "7"] {
        fixture.press(cx, key);
    }
    assert_eq!(fixture.selected(cx).as_deref(), Some("r777"));
    assert!(fixture.selection_shows(cx));
    fixture.press(cx, "escape");

    fixture.reveal(cx, "r500");
    assert_eq!(fixture.selected(cx).as_deref(), Some("r500"));
    assert!(fixture.selection_shows(cx));
    fixture.reveal(cx, "r1000");
    assert_eq!(fixture.selected(cx).as_deref(), Some("r500"), "not loaded");
}

#[gpui::test]
fn a_reveal_of_a_loaded_row_does_not_wait_for_the_next_page(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.reveal(cx, "r99");
    cx.read(|cx| {
        let tree = fixture.inner.window.read(cx).unwrap();
        assert!(tree.is_loading());
    });
    fixture.reveal(cx, "r3");
    assert_eq!(fixture.selected(cx).as_deref(), Some("r3"));
    // A row that may be on the page waits for it.
    fixture.reveal(cx, "r120");
    assert_eq!(fixture.selected(cx).as_deref(), Some("r3"));
    fixture.answer(cx, rows(100..150), false);
    assert_eq!(fixture.selected(cx).as_deref(), Some("r120"));
}

#[gpui::test]
fn the_children_of_a_row_page_on_their_own(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    fixture.invalidate(cx);
    let mut folder = plain("folder");
    folder.collapsible_state = TreeCollapsibleState::Expanded;
    fixture.requested();
    fixture.answer(cx, vec![folder, plain("after")], false);
    let parent = Some("folder".to_owned());
    assert_eq!(fixture.requested(), [(parent.clone(), None, 0)]);
    let generation = fixture.read(cx, |tree| tree.children[&parent].generation);
    let page = |items| TreeChildrenPage { items, more: true };
    assert!(fixture.answer_to(cx, Some("folder"), generation, Ok(page(rows(0..5)))));
    assert_eq!(
        fixture.requested(),
        [(parent.clone(), Some("r4".to_owned()), 0)]
    );
    let generation = fixture.read(cx, |tree| tree.children[&parent].generation);
    let last = TreeChildrenPage::from(rows(5..7));
    assert!(fixture.answer_to(cx, Some("folder"), generation, Ok(last)));
    assert_eq!(
        fixture.read(cx, |tree| tree.visible_labels()),
        ["folder", "r0", "r1", "r2", "r3", "r4", "r5", "r6", "after"]
    );
}

#[gpui::test]
fn rows_flatten_and_measure_again_only_when_they_change(cx: &mut TestAppContext) {
    let fixture = PagedFixture::new(cx);
    let before = fixture.read(cx, |tree| tree.visible_rows());
    fixture.press(cx, "down");
    fixture.press(cx, "down");
    let after = fixture.read(cx, |tree| tree.visible_rows());
    assert!(Rc::ptr_eq(&before, &after));
    let measured = |cx: &mut TestAppContext, row| {
        fixture.read(cx, |tree| {
            tree.list
                .bounds_for_item(row)
                .map(|bounds| f32::from(bounds.size.height))
        })
    };
    let height = measured(cx, 2).unwrap();

    // A row that grows keeps its place and takes its new height.
    fixture.invalidate(cx);
    let mut items = rows(0..100);
    items[2] = detailed("r2", "one\ntwo\nthree", None);
    fixture.answer(cx, items, true);
    assert!(measured(cx, 2).unwrap() > height);
    assert_eq!(measured(cx, 3), Some(height));
}
