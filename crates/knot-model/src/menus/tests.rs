use super::*;
use knot_protocol::ExtensionId;
use knot_protocol::ExtensionKey;
use knot_protocol::ExtensionLifecycleId;

fn owner(lifecycle: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(lifecycle))
}

fn item(command: &str) -> MenuItem {
    MenuItem {
        command: command.into(),
        arguments: CommandArgumentValue::Null,
        group: None,
        order: 0,
        view: None,
        context: None,
        when: Condition::default(),
        multiple: false,
    }
}

fn titles(groups: &[Vec<MenuEntry>]) -> Vec<Vec<&str>> {
    groups
        .iter()
        .map(|group| group.iter().map(|entry| entry.title.as_str()).collect())
        .collect()
}

fn show(registry: &MenuRegistry, view: Option<&str>, contexts: &[&str]) -> Vec<Vec<MenuEntry>> {
    let scope = MenuScope {
        view,
        contexts,
        condition: None,
        several: false,
    };
    registry.groups(MenuLocation::Tab, scope, |command| CommandLabel {
        title: command.to_uppercase(),
        icon: (command == "iconic").then(|| "copy".to_owned()),
    })
}

#[test]
fn locations_are_a_fixed_set() {
    assert_eq!(MenuLocation::parse("tab"), Some(MenuLocation::Tab));
    assert_eq!(
        MenuLocation::parse("menubar.go"),
        Some(MenuLocation::MenubarGo)
    );
    assert_eq!(
        MenuLocation::parse("resource"),
        Some(MenuLocation::Resource)
    );
    assert!(!MenuLocation::Resource.is_menubar());
    assert_eq!(MenuLocation::parse("menubar.help"), None);
    assert_eq!(MenuLocation::parse("Tab"), None);
}

#[test]
fn items_sort_by_group_then_order_then_title_whatever_the_registration_order() {
    let mut registry = MenuRegistry::default();
    let add = |registry: &mut MenuRegistry, command: &str, group: Option<&str>, order: i64| {
        registry
            .add(
                owner(1),
                MenuLocation::Tab,
                MenuItem {
                    group: group.map(Into::into),
                    order,
                    ..item(command)
                },
            )
            .unwrap();
    };
    add(&mut registry, "ungrouped", None, 0);
    add(&mut registry, "split", Some("2_split"), 0);
    add(&mut registry, "close-b", Some("1_close"), 1);
    add(&mut registry, "close-z", Some("1_close"), 0);
    add(&mut registry, "close-a", Some("1_close"), 0);
    assert_eq!(
        titles(&show(&registry, None, &[])),
        [
            vec!["CLOSE-A", "CLOSE-Z", "CLOSE-B"],
            vec!["SPLIT"],
            vec!["UNGROUPED"],
        ]
    );
}

#[test]
fn entries_carry_the_commands_icon() {
    let mut registry = MenuRegistry::default();
    for command in ["iconic", "plain"] {
        registry
            .add(owner(1), MenuLocation::Tab, item(command))
            .unwrap();
    }
    let groups = show(&registry, None, &[]);
    assert_eq!(groups[0][0].icon.as_deref(), Some("copy"));
    assert_eq!(groups[0][1].icon, None);
}

#[test]
fn arguments_travel_with_the_item() {
    let mut registry = MenuRegistry::default();
    registry
        .add(
            owner(1),
            MenuLocation::Tab,
            MenuItem {
                arguments: CommandArgumentValue::Boolean(true),
                ..item("a.b")
            },
        )
        .unwrap();
    let groups = show(&registry, None, &[]);
    assert_eq!(groups[0][0].command, "a.b");
    assert_eq!(groups[0][0].arguments, CommandArgumentValue::Boolean(true));
}

#[test]
fn scoped_items_show_only_on_matching_surfaces() {
    let mut registry = MenuRegistry::default();
    let scoped = |command: &str, view: Option<&str>, context: Option<&str>| MenuItem {
        view: view.map(Into::into),
        context: context.map(Into::into),
        ..item(command)
    };
    for scoped in [
        scoped("all", None, None),
        scoped("editor", Some("editor"), None),
        scoped("terminal", Some("terminal"), None),
        scoped("selection", Some("editor"), Some("selection")),
    ] {
        registry.add(owner(1), MenuLocation::Tab, scoped).unwrap();
    }
    let shown = |view, contexts: &[&str]| {
        let groups = show(&registry, view, contexts);
        let mut names = groups
            .into_iter()
            .flatten()
            .map(|entry| entry.command)
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_eq!(shown(Some("editor"), &[]), ["all", "editor"]);
    assert_eq!(
        shown(Some("editor"), &["selection"]),
        ["all", "editor", "selection"]
    );
    assert_eq!(shown(Some("terminal"), &["selection"]), ["all", "terminal"]);
    assert_eq!(shown(None, &[]), ["all"]);
}

#[test]
fn locations_keep_their_own_items() {
    let mut registry = MenuRegistry::default();
    registry
        .add(owner(1), MenuLocation::Content, item("content"))
        .unwrap();
    assert!(show(&registry, None, &[]).is_empty());
}

#[test]
fn removing_an_item_or_a_lifecycle_removes_its_items() {
    let mut registry = MenuRegistry::default();
    let first = registry
        .add(owner(1), MenuLocation::Tab, item("one"))
        .unwrap();
    registry
        .add(owner(2), MenuLocation::Tab, item("two"))
        .unwrap();
    registry
        .add(owner(2), MenuLocation::Tab, item("three"))
        .unwrap();
    assert!(!registry.remove(owner(2), first));
    assert!(registry.remove(owner(1), first));
    assert!(!registry.remove(owner(1), first));
    registry.remove_lifecycle(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(2),
    ));
    assert!(show(&registry, None, &[]).is_empty());
}

#[test]
fn invalid_items_are_rejected() {
    let mut registry = MenuRegistry::default();
    let scoped = |view: Option<&str>, context: Option<&str>, when: &[&str]| MenuItem {
        view: view.map(Into::into),
        context: context.map(Into::into),
        when: Condition::parse(when).unwrap(),
        ..item("a")
    };
    for (location, item, expected) in [
        (MenuLocation::Tab, item(""), "command must not be empty"),
        (
            MenuLocation::MenubarFile,
            scoped(Some("editor"), None, &[]),
            "view must not be given in the menu bar",
        ),
        (
            MenuLocation::MenubarGo,
            scoped(None, Some("selection"), &[]),
            "context must not be given in the menu bar",
        ),
        (
            MenuLocation::MenubarGo,
            scoped(None, None, &["resource:file"]),
            "when must not be given in the menu bar",
        ),
        (
            MenuLocation::Content,
            scoped(None, Some("selection"), &[]),
            "context needs a view",
        ),
        (
            MenuLocation::Content,
            scoped(Some("editor"), Some(""), &[]),
            "context must not be empty",
        ),
    ] {
        let Err(DecodeError::Field(error)) = registry.add(owner(1), location, item) else {
            panic!("expected: {expected}");
        };
        assert_eq!(error.to_string(), expected);
    }
    assert!(
        registry
            .add(owner(1), MenuLocation::MenubarEdit, item("a"))
            .is_ok()
    );
}

#[test]
fn an_item_shows_only_where_its_condition_holds() {
    use knot_protocol::CommandResourceKind;
    let mut registry = MenuRegistry::default();
    for (command, terms) in [
        ("any", &[][..]),
        ("file", &["resource:file"][..]),
        ("folder", &["!resource:file", "!view:builtin.explorer"][..]),
    ] {
        let item = MenuItem {
            when: Condition::parse(terms).unwrap(),
            ..item(command)
        };
        registry
            .add(owner(1), MenuLocation::Resource, item)
            .unwrap();
    }
    let show = |condition: Option<&ContextScope>| {
        let scope = MenuScope {
            condition,
            ..MenuScope::default()
        };
        registry
            .entries(MenuLocation::Resource, scope, |command| CommandLabel {
                title: command.to_owned(),
                icon: None,
            })
            .into_iter()
            .map(|(_, entry)| entry.title)
            .collect::<Vec<_>>()
    };
    let mut context = ContextScope {
        resource: Some(CommandResourceKind::File),
        ..ContextScope::default()
    };
    assert_eq!(show(Some(&context)), ["any", "file"]);
    context.resource = Some(CommandResourceKind::Root);
    assert_eq!(show(Some(&context)), ["any", "folder"]);
    context.view = Some("builtin.explorer".into());
    assert_eq!(show(Some(&context)), ["any"]);
    // Without a scope to evaluate them against, conditions do not hold.
    assert_eq!(show(None), ["any"]);
}

#[test]
fn the_menu_of_several_rows_shows_only_multiple_items() {
    let mut registry = MenuRegistry::default();
    let multiple = |command: &str| MenuItem {
        multiple: true,
        ..item(command)
    };
    for item in [item("one"), multiple("many")] {
        registry
            .add(owner(1), MenuLocation::Resource, item)
            .unwrap();
    }
    for (several, expected) in [(false, &["many", "one"][..]), (true, &["many"])] {
        let scope = MenuScope {
            several,
            ..MenuScope::default()
        };
        let groups = registry.groups(MenuLocation::Resource, scope, |command| CommandLabel {
            title: command.to_owned(),
            icon: None,
        });
        assert_eq!(titles(&groups), [expected]);
    }
    let Err(DecodeError::Field(error)) = registry.add(owner(1), MenuLocation::Tab, multiple("tab"))
    else {
        panic!("a tab item takes no multiple");
    };
    assert_eq!(
        error.to_string(),
        "multiple can be given only in the resource menu"
    );
}

#[test]
fn a_malformed_condition_does_not_decode() {
    let parse =
        |value: serde_json::Value| knot_protocol::arguments::decode_test_value::<MenuItem>(&value);
    let item = parse(serde_json::json!({ "command": "a", "when": ["resource:file"] })).unwrap();
    assert!(!item.when.is_empty());
    assert!(parse(serde_json::json!({ "command": "a", "when": ["resource:tab"] })).is_err());
}

#[test]
fn a_folder_configuration_item_shows_only_in_windows_holding_its_root() {
    let mut registry = MenuRegistry::default();
    registry
        .add(owner(1), MenuLocation::Content, item("package"))
        .unwrap();
    registry
        .add(owner(2), MenuLocation::Content, item("folder"))
        .unwrap();
    let root = crate::resource::ResourceUri::parse("file:///work").unwrap();
    let mut context = ContextScope::default();
    context.owners.admit(
        knot_protocol::ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(2)),
        &root,
    );
    let show = |context: &ContextScope| {
        let scope = MenuScope {
            condition: Some(context),
            ..MenuScope::default()
        };
        registry
            .entries(MenuLocation::Content, scope, |command| CommandLabel {
                title: command.to_owned(),
                icon: None,
            })
            .into_iter()
            .map(|(_, entry)| entry.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(show(&context), ["package"]);
    context.roots.push(root);
    assert_eq!(show(&context), ["folder", "package"]);
}
