use knot_protocol::ExtensionId;
use knot_protocol::ExtensionLifecycleId;
use serde_json::json;

use super::*;

const KEY: &str = "test.width";

fn scope(language: Option<&str>, view: Option<&str>) -> SettingsScope {
    SettingsScope {
        language: language.map(Into::into),
        view: view.map(Into::into),
        document: None,
        path: None,
        resource: None,
    }
}

fn rust_editor() -> SettingsScope {
    scope(Some("rust"), Some("editor"))
}

fn extension(lifecycle: u64) -> SettingOwner {
    SettingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(lifecycle),
    ))
}

fn definition(value_type: SettingType, default: Value) -> SettingDefinition {
    SettingDefinition {
        key: KEY.into(),
        value_type,
        default,
        description: "A test width".into(),
    }
}

fn store_with_integer() -> SettingsStore {
    let mut store = SettingsStore::default();
    store
        .define(extension(1), definition(SettingType::Integer, json!(10)))
        .unwrap();
    store
}

#[test]
fn native_definitions_resolve_their_default() {
    let store = SettingsStore::default();
    assert_eq!(
        store.get(EDITOR_TAB_SIZE.key(), &rust_editor()),
        Some(&json!(4))
    );
    assert_eq!(
        store.definition(EDITOR_TAB_SIZE.key()).unwrap().value_type,
        SettingType::Integer
    );
}

#[test]
fn terminal_settings_resolve_their_defaults() {
    let store = SettingsStore::default();
    assert_eq!(
        store.get(
            TERMINAL_MOUSE_REPORTING_ENABLED.key(),
            &SettingsScope::default()
        ),
        Some(&json!(true))
    );
    assert_eq!(
        store.get(TERMINAL_CURSOR_STYLE.key(), &SettingsScope::default()),
        Some(&json!("block"))
    );
}

#[test]
fn text_lists_accept_only_strings() {
    let mut store = SettingsStore::default();
    assert_eq!(
        store.get(STATUS_BAR_HIDDEN_ITEMS.key(), &SettingsScope::default()),
        Some(&json!([]))
    );
    store
        .set(
            STATUS_BAR_HIDDEN_ITEMS.key(),
            json!(["position", "language"]),
            SettingsScope::default(),
        )
        .unwrap();
    for invalid in [json!("position"), json!(["position", 3])] {
        assert_eq!(
            store.set(
                STATUS_BAR_HIDDEN_ITEMS.key(),
                invalid,
                SettingsScope::default()
            ),
            Err(SettingsError::TypeMismatch {
                expected: SettingType::Strings
            })
        );
    }
    assert_eq!(
        store.get(STATUS_BAR_HIDDEN_ITEMS.key(), &SettingsScope::default()),
        Some(&json!(["position", "language"]))
    );
}

#[test]
fn a_rulers_setting_accepts_only_a_list_of_integers() {
    let mut store = SettingsStore::default();
    assert_eq!(
        store.get(EDITOR_RULERS.key(), &SettingsScope::default()),
        Some(&json!([]))
    );
    store
        .set(
            EDITOR_RULERS.key(),
            json!([72, 100]),
            SettingsScope::default(),
        )
        .unwrap();
    for invalid in [json!(72), json!(["72"]), json!([72.5])] {
        assert_eq!(
            store.set(EDITOR_RULERS.key(), invalid, SettingsScope::default()),
            Err(SettingsError::TypeMismatch {
                expected: SettingType::Integers
            })
        );
    }
}

#[test]
fn an_indent_size_accepts_an_integer_or_text() {
    let mut store = SettingsStore::default();
    assert_eq!(
        store.get(EDITOR_INDENT_SIZE.key(), &SettingsScope::default()),
        Some(&json!("tabSize"))
    );
    for valid in [json!(2), json!("tabSize")] {
        store
            .set(EDITOR_INDENT_SIZE.key(), valid, SettingsScope::default())
            .unwrap();
    }
    for invalid in [json!(2.5), json!(true), json!([2])] {
        assert_eq!(
            store.set(EDITOR_INDENT_SIZE.key(), invalid, SettingsScope::default()),
            Err(SettingsError::TypeMismatch {
                expected: SettingType::IntegerOrString
            })
        );
    }
    assert_eq!(
        knot_protocol::arguments::decode_test_value(&json!("integerOrString")),
        Ok(SettingType::IntegerOrString)
    );
}

#[test]
fn find_skips_the_default_and_reports_undefined_keys() {
    let mut store = store_with_integer();
    assert_eq!(store.find(KEY, &rust_editor()), None);
    assert_eq!(store.find("test.missing", &rust_editor()), None);
    store.set(KEY, json!(2), SettingsScope::default()).unwrap();
    assert_eq!(store.find(KEY, &rust_editor()), Some(&json!(2)));
    assert_eq!(store.find("test.missing", &rust_editor()), None);
}

#[test]
fn unscoped_value_replaces_the_default() {
    let mut store = store_with_integer();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(10)));
    store.set(KEY, json!(2), SettingsScope::default()).unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(2)));
    assert_eq!(store.get(KEY, &SettingsScope::default()), Some(&json!(2)));
}

#[test]
fn scoped_value_beats_a_later_unscoped_one() {
    let mut store = store_with_integer();
    store.set(KEY, json!(8), scope(Some("rust"), None)).unwrap();
    store.set(KEY, json!(2), SettingsScope::default()).unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(8)));
    assert_eq!(
        store.get(KEY, &scope(Some("python"), Some("editor"))),
        Some(&json!(2))
    );
}

#[test]
fn more_facts_beat_fewer() {
    let mut store = store_with_integer();
    store.set(KEY, json!(3), rust_editor()).unwrap();
    store.set(KEY, json!(8), scope(Some("rust"), None)).unwrap();
    store
        .set(KEY, json!(5), scope(None, Some("editor")))
        .unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(3)));
    assert_eq!(
        store.get(KEY, &scope(Some("rust"), Some("search.results"))),
        Some(&json!(8))
    );
}

#[test]
fn ties_go_to_the_last_write_and_a_re_set_moves_later() {
    let mut store = store_with_integer();
    store.set(KEY, json!(8), scope(Some("rust"), None)).unwrap();
    store
        .set(KEY, json!(5), scope(None, Some("editor")))
        .unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(5)));

    store.set(KEY, json!(9), scope(Some("rust"), None)).unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(9)));
}

#[test]
fn reset_reveals_the_next_match() {
    let mut store = store_with_integer();
    store.set(KEY, json!(2), SettingsScope::default()).unwrap();
    store.set(KEY, json!(8), scope(Some("rust"), None)).unwrap();
    assert!(store.reset(KEY, &scope(Some("rust"), None)));
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(2)));
    assert!(!store.reset(KEY, &scope(Some("rust"), None)));
    assert!(store.reset(KEY, &SettingsScope::default()));
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(10)));
}

#[test]
fn mismatched_facts_are_ignored() {
    let mut store = store_with_integer();
    store
        .set(KEY, json!(8), scope(Some("python"), None))
        .unwrap();
    store
        .set(KEY, json!(6), scope(None, Some("terminal")))
        .unwrap();
    store
        .set(KEY, json!(7), scope(Some("rust"), Some("terminal")))
        .unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(10)));
    // A context without a language matches no language-scoped value.
    assert_eq!(
        store.get(KEY, &scope(None, Some("editor"))),
        Some(&json!(10))
    );
}

#[test]
fn definition_adopts_pending_values() {
    let mut store = SettingsStore::default();
    store.set(KEY, json!(6), scope(Some("rust"), None)).unwrap();
    let dropped = store
        .define(extension(1), definition(SettingType::Integer, json!(10)))
        .unwrap();
    assert!(dropped.is_empty());
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(6)));
}

#[test]
fn definition_drops_mismatching_pending_values() {
    let mut store = SettingsStore::default();
    store
        .set(KEY, json!("wide"), scope(Some("rust"), None))
        .unwrap();
    store.set(KEY, json!(6), SettingsScope::default()).unwrap();
    let dropped = store
        .define(extension(1), definition(SettingType::Integer, json!(10)))
        .unwrap();
    assert_eq!(dropped, vec![scope(Some("rust"), None)]);
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(6)));
}

#[test]
fn typed_writes_are_checked_after_definition() {
    let mut store = store_with_integer();
    for value in [json!("4"), json!(4.5), json!(true), json!(null)] {
        assert_eq!(
            store.set(KEY, value, SettingsScope::default()),
            Err(SettingsError::TypeMismatch {
                expected: SettingType::Integer
            })
        );
    }
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(10)));

    let mut number = SettingsStore::default();
    number
        .define(extension(1), definition(SettingType::Number, json!(1.5)))
        .unwrap();
    number.set(KEY, json!(2), SettingsScope::default()).unwrap();
    number
        .set(KEY, json!(2.5), SettingsScope::default())
        .unwrap();
    assert_eq!(
        number.set(KEY, json!("2"), SettingsScope::default()),
        Err(SettingsError::TypeMismatch {
            expected: SettingType::Number
        })
    );
}

#[test]
fn definition_rejects_a_mismatching_default() {
    let mut store = SettingsStore::default();
    assert_eq!(
        store.define(extension(1), definition(SettingType::Boolean, json!(1))),
        Err(SettingsError::TypeMismatch {
            expected: SettingType::Boolean
        })
    );
    assert_eq!(
        store.define(extension(1), definition(SettingType::String, json!(true))),
        Err(SettingsError::TypeMismatch {
            expected: SettingType::String
        })
    );
    assert!(store.definition(KEY).is_none());
}

#[test]
fn duplicate_definitions_are_rejected() {
    let mut store = store_with_integer();
    assert_eq!(
        store.define(extension(2), definition(SettingType::Integer, json!(1))),
        Err(SettingsError::DuplicateSetting)
    );
    let native = SettingDefinition {
        key: EDITOR_TAB_SIZE.key().into(),
        ..definition(SettingType::Integer, json!(2))
    };
    assert_eq!(
        store.define(extension(2), native),
        Err(SettingsError::DuplicateSetting)
    );
}

#[test]
fn teardown_removes_definitions_and_keeps_values() {
    let mut store = store_with_integer();
    store.set(KEY, json!(3), SettingsScope::default()).unwrap();
    assert!(!store.remove_lifecycle(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(2)
    )));
    assert!(store.remove_lifecycle(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1)
    )));
    assert!(store.definition(KEY).is_none());
    assert_eq!(store.get(KEY, &rust_editor()), None);
    assert!(store.definition(EDITOR_TAB_SIZE.key()).is_some());

    // The restarted lifecycle defines the key again and finds its value.
    store
        .define(extension(2), definition(SettingType::Integer, json!(10)))
        .unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(3)));
}

#[test]
fn undefined_keys_are_inert() {
    let mut store = SettingsStore::default();
    store
        .set(
            "test.typo",
            json!({ "any": "json" }),
            SettingsScope::default(),
        )
        .unwrap();
    assert_eq!(store.get("test.typo", &SettingsScope::default()), None);
    assert!(store.reset("test.typo", &SettingsScope::default()));
}

fn document(id: &str) -> SettingsScope {
    SettingsScope {
        document: Some(id.into()),
        ..rust_editor()
    }
}

#[test]
fn a_document_value_beats_language_and_view_values_whenever_written() {
    let mut store = store_with_integer();
    store.set(KEY, json!(4), document("a")).unwrap();
    store.set(KEY, json!(8), rust_editor()).unwrap();
    store
        .set(KEY, json!(6), scope(None, Some("editor")))
        .unwrap();
    assert_eq!(store.get(KEY, &document("a")), Some(&json!(4)));
    assert_eq!(store.get(KEY, &document("b")), Some(&json!(8)));
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(8)));
}

#[test]
fn equal_document_scopes_resolve_to_the_latest_write() {
    let mut store = store_with_integer();
    store.set(KEY, json!(4), document("a")).unwrap();
    store.set(KEY, json!(2), document("a")).unwrap();
    assert_eq!(store.get(KEY, &document("a")), Some(&json!(2)));
}

#[test]
fn a_read_without_a_document_ignores_document_values() {
    let mut store = store_with_integer();
    store.set(KEY, json!(4), document("a")).unwrap();
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(10)));
}

#[test]
fn releasing_a_document_drops_only_its_values() {
    let mut store = store_with_integer();
    store.set(KEY, json!(4), document("a")).unwrap();
    store.set(KEY, json!(5), document("b")).unwrap();
    store.set(KEY, json!(8), rust_editor()).unwrap();
    store.release_document("a");
    assert_eq!(store.get(KEY, &document("a")), Some(&json!(8)));
    assert_eq!(store.get(KEY, &document("b")), Some(&json!(5)));
}

#[test]
fn document_values_list_only_entries_scoped_exactly_to_the_document() {
    let mut store = SettingsStore::default();
    let only = |id: &str| SettingsScope {
        document: Some(id.into()),
        ..Default::default()
    };
    store.set(KEY, json!(4), only("a")).unwrap();
    store.set("ext.unknown", json!("x"), only("a")).unwrap();
    store.set(KEY, json!(5), only("b")).unwrap();
    store.set(KEY, json!(8), rust_editor()).unwrap();
    store
        .set(
            KEY,
            json!(6),
            SettingsScope {
                document: Some("a".into()),
                language: Some("rust".into()),
                view: None,
                path: None,
                resource: None,
            },
        )
        .unwrap();
    assert_eq!(
        store.document_values("a"),
        [
            ("ext.unknown".to_owned(), json!("x")),
            (KEY.to_owned(), json!(4))
        ]
    );
    assert!(store.document_values("c").is_empty());
}

#[test]
fn terminals_resolve_their_own_font_size() {
    let mut store = SettingsStore::default();
    let terminal = scope(None, Some("terminal"));
    assert_eq!(store.get(FONT_SIZE.key(), &terminal), Some(&json!(14.)));
    store
        .set(FONT_SIZE.key(), json!(16.5), SettingsScope::default())
        .unwrap();
    store
        .set(FONT_SIZE.key(), json!(12), terminal.clone())
        .unwrap();
    assert_eq!(
        store.get(FONT_SIZE.key(), &rust_editor()),
        Some(&json!(16.5))
    );
    assert_eq!(store.get(FONT_SIZE.key(), &terminal), Some(&json!(12)));
    assert_eq!(
        store.check(FONT_SIZE.key(), &json!("large")),
        Err(SettingsError::TypeMismatch {
            expected: SettingType::Number
        })
    );
}

#[test]
fn file_cleanup_settings_default_on_and_read_any_other_text_as_modified() {
    let mut store = SettingsStore::default();
    let context = rust_editor();
    assert_eq!(
        store.get(FILES_TRIM_TRAILING_WHITESPACE.key(), &context),
        Some(&json!("modified"))
    );
    assert_eq!(
        store.get(FILES_INSERT_FINAL_NEWLINE.key(), &context),
        Some(&json!(true))
    );
    store
        .set(
            FILES_TRIM_TRAILING_WHITESPACE.key(),
            json!("off"),
            scope(Some("markdown"), None),
        )
        .unwrap();
    assert_eq!(
        store.get(
            FILES_TRIM_TRAILING_WHITESPACE.key(),
            &scope(Some("markdown"), Some("editor"))
        ),
        Some(&json!("off"))
    );
    assert_eq!(
        store.get(FILES_TRIM_TRAILING_WHITESPACE.key(), &context),
        Some(&json!("modified"))
    );
}

#[test]
fn file_ignore_settings_default_to_the_shared_policy() {
    let store = SettingsStore::default();
    let context = rust_editor();
    assert_eq!(
        store.get(FILES_HIDDEN.key(), &context),
        Some(&json!([
            ".git",
            ".hg",
            ".svn",
            ".jj",
            "CVS",
            ".DS_Store",
            "Thumbs.db"
        ]))
    );
    assert_eq!(store.get(FILES_IGNORED.key(), &context), Some(&json!([])));
    assert_eq!(
        store.get(FILES_RESPECT_GITIGNORE.key(), &context),
        Some(&json!(true))
    );
}

#[test]
fn a_scope_names_its_facts() {
    assert_eq!(SettingsScope::default().describe(), "every context");
    assert_eq!(rust_editor().describe(), "language rust, view editor");
}

#[test]
fn a_batch_of_settings_writes_every_value_or_none() {
    let mut store = SettingsStore::default();
    store
        .define(extension(1), definition(SettingType::Integer, json!(4)))
        .unwrap();
    let scope = rust_editor();
    let rejected = store.set_all(
        vec![
            ("other.key".into(), json!(true)),
            (KEY.into(), json!("wide")),
        ],
        &scope,
    );
    assert!(matches!(
        rejected,
        Err((key, SettingsError::TypeMismatch { .. })) if key == KEY
    ));
    assert_eq!(store.get("other.key", &scope), None);
    let written = store.set_all(vec![(KEY.into(), json!(8))], &scope).unwrap();
    assert_eq!(written, [KEY]);
    assert_eq!(store.get(KEY, &scope), Some(&json!(8)));
}

#[test]
fn every_native_key_is_declared_for_extensions() {
    let mut native = native_definitions()
        .into_iter()
        .map(|definition| definition.key)
        .collect::<Vec<_>>();
    native.sort_unstable();
    let mut declared = include_str!("../../../knot-host/src/js/knot/settings.d.ts")
        .split("export interface Settings {")
        .nth(1)
        .unwrap()
        .split("\n  }")
        .next()
        .unwrap()
        .lines()
        .filter_map(|line| line.trim().strip_prefix('"'))
        .filter_map(|line| line.split('"').next())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    declared.sort_unstable();
    assert_eq!(
        declared, native,
        "declare every native setting in knot/settings.d.ts"
    );
}

fn language_scope(language: &str) -> SettingsScope {
    scope(Some(language), None)
}

fn add_default(store: &mut SettingsStore, lifecycle: u64, registration: u64, value: i64) {
    store
        .add_language_defaults(
            ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(lifecycle)),
            registration,
            "make",
            vec![(KEY.into(), json!(value))],
        )
        .unwrap();
}

#[test]
fn a_language_default_ranks_between_user_language_and_global_values() {
    let mut store = store_with_integer();
    let make = || SettingsScope {
        language: Some("make".into()),
        view: Some("editor".into()),
        document: Some("doc".into()),
        path: None,
        resource: None,
    };
    add_default(&mut store, 2, 1, 20);
    assert_eq!(store.get(KEY, &make()), Some(&json!(20)));
    assert_eq!(store.get(KEY, &language_scope("rust")), Some(&json!(10)));

    // A global user value loses to the default.
    store.set(KEY, json!(30), SettingsScope::default()).unwrap();
    assert_eq!(store.get(KEY, &make()), Some(&json!(20)));

    // A user value for the language, or any one-fact scope, beats it.
    store.set(KEY, json!(40), language_scope("make")).unwrap();
    assert_eq!(store.get(KEY, &make()), Some(&json!(40)));
    store.reset(KEY, &language_scope("make"));
    store
        .set(KEY, json!(50), scope(None, Some("editor")))
        .unwrap();
    assert_eq!(store.get(KEY, &make()), Some(&json!(50)));
    store.reset(KEY, &scope(None, Some("editor")));

    // A document value beats everything.
    let document = SettingsScope {
        document: Some("doc".into()),
        ..Default::default()
    };
    store.set(KEY, json!(60), document).unwrap();
    assert_eq!(store.get(KEY, &make()), Some(&json!(60)));
}

#[test]
fn the_latest_registration_decides_a_language_default() {
    let mut store = store_with_integer();
    add_default(&mut store, 2, 1, 20);
    add_default(&mut store, 3, 2, 21);
    assert_eq!(store.get(KEY, &language_scope("make")), Some(&json!(21)));
    store.remove_language_defaults(
        ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(3)),
        2,
    );
    assert_eq!(store.get(KEY, &language_scope("make")), Some(&json!(20)));
}

#[test]
fn language_defaults_end_with_their_registration_or_lifecycle() {
    let mut store = store_with_integer();
    add_default(&mut store, 2, 1, 20);
    add_default(&mut store, 2, 2, 21);
    assert_eq!(
        store.remove_language_defaults(
            ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(2)),
            2
        ),
        vec![KEY.to_owned()]
    );
    assert_eq!(store.get(KEY, &language_scope("make")), Some(&json!(20)));
    assert_eq!(
        store.remove_lifecycle_language_defaults(ExtensionKey::new(
            ExtensionId::new(1),
            ExtensionLifecycleId::new(2)
        )),
        vec![KEY.to_owned()]
    );
    assert_eq!(store.get(KEY, &language_scope("make")), Some(&json!(10)));
    assert!(
        store
            .remove_lifecycle_language_defaults(ExtensionKey::new(
                ExtensionId::new(1),
                ExtensionLifecycleId::new(2)
            ))
            .is_empty()
    );
}

#[test]
fn language_defaults_reject_undefined_keys_and_mismatched_values() {
    let mut store = store_with_integer();
    let add = |store: &mut SettingsStore, values| {
        store.add_language_defaults(
            ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(2)),
            1,
            "make",
            values,
        )
    };
    assert_eq!(
        add(&mut store, vec![("test.missing".into(), json!(1))]),
        Err(("test.missing".into(), SettingsError::UndefinedSetting))
    );
    // One bad value rejects the others too.
    assert_eq!(
        add(
            &mut store,
            vec![(KEY.into(), json!(5)), (KEY.into(), json!("wide"))]
        ),
        Err((
            KEY.into(),
            SettingsError::TypeMismatch {
                expected: SettingType::Integer
            }
        ))
    );
    assert_eq!(store.get(KEY, &language_scope("make")), Some(&json!(10)));
}

fn path_scope(glob: &str) -> SettingsScope {
    SettingsScope {
        path: Some(glob.into()),
        ..SettingsScope::default()
    }
}

fn at(path: &str) -> SettingsScope {
    SettingsScope {
        path: Some(path.into()),
        ..rust_editor()
    }
}

#[test]
fn a_path_value_applies_to_documents_under_its_folder_only() {
    let mut store = store_with_integer();
    store.set(KEY, json!(2), path_scope("/repo/**")).unwrap();
    assert_eq!(store.get(KEY, &at("/repo/src/a.rs")), Some(&json!(2)));
    assert_eq!(store.get(KEY, &at("/other/a.rs")), Some(&json!(10)));
    assert_eq!(store.get(KEY, &rust_editor()), Some(&json!(10)));
}

#[test]
fn a_single_star_stays_within_one_folder() {
    let mut store = store_with_integer();
    store.set(KEY, json!(2), path_scope("/repo/*.rs")).unwrap();
    assert_eq!(store.get(KEY, &at("/repo/a.rs")), Some(&json!(2)));
    assert_eq!(store.get(KEY, &at("/repo/src/a.rs")), Some(&json!(10)));
}

#[test]
fn a_path_and_language_value_beats_a_path_value_which_beats_an_unscoped_one() {
    let mut store = store_with_integer();
    let both = SettingsScope {
        language: Some("rust".into()),
        ..path_scope("/repo/**")
    };
    store.set(KEY, json!(8), both).unwrap();
    store.set(KEY, json!(4), path_scope("/repo/**")).unwrap();
    store.set(KEY, json!(6), SettingsScope::default()).unwrap();
    assert_eq!(store.get(KEY, &at("/repo/a.rs")), Some(&json!(8)));
    let text = SettingsScope {
        language: Some("text".into()),
        ..at("/repo/a.txt")
    };
    assert_eq!(store.get(KEY, &text), Some(&json!(4)));
    assert_eq!(store.get(KEY, &at("/elsewhere/a.rs")), Some(&json!(6)));
}

#[test]
fn path_ties_go_to_the_latest_write_including_a_document_value() {
    let mut store = store_with_integer();
    store.set(KEY, json!(2), path_scope("/repo/**")).unwrap();
    store
        .set(KEY, json!(4), path_scope("/repo/src/**"))
        .unwrap();
    assert_eq!(store.get(KEY, &at("/repo/src/a.rs")), Some(&json!(4)));
    store.set(KEY, json!(2), path_scope("/repo/**")).unwrap();
    assert_eq!(store.get(KEY, &at("/repo/src/a.rs")), Some(&json!(2)));

    let doc = SettingsScope {
        document: Some("d".into()),
        ..at("/repo/src/a.rs")
    };
    let only_document = SettingsScope {
        document: Some("d".into()),
        ..SettingsScope::default()
    };
    store.set(KEY, json!(7), only_document).unwrap();
    assert_eq!(store.get(KEY, &doc), Some(&json!(7)));
    store.set(KEY, json!(3), path_scope("/repo/**")).unwrap();
    assert_eq!(store.get(KEY, &doc), Some(&json!(3)));
}

#[test]
fn resetting_a_path_scope_removes_only_that_glob() {
    let mut store = store_with_integer();
    store.set(KEY, json!(2), path_scope("/repo/**")).unwrap();
    store
        .set(KEY, json!(4), path_scope("/repo/src/**"))
        .unwrap();
    assert!(!store.reset(KEY, &path_scope("/repo/lib/**")));
    assert!(store.reset(KEY, &path_scope("/repo/src/**")));
    assert_eq!(store.get(KEY, &at("/repo/src/a.rs")), Some(&json!(2)));
}

#[test]
fn an_invalid_path_glob_is_rejected() {
    let mut store = store_with_integer();
    assert!(matches!(
        store.set(KEY, json!(2), path_scope("/repo/[")),
        Err(SettingsError::InvalidPath(_))
    ));
    assert!(
        store
            .set_all(vec![(KEY.into(), json!(2))], &path_scope("/repo/["))
            .is_err()
    );
    assert_eq!(path_scope("/repo/**").describe(), "path /repo/**");
}

fn round_trips<T: SettingValue + Clone + PartialEq + std::fmt::Debug>(value: T) {
    let json = value.clone().write();
    assert!(T::TYPE.accepts(&json), "{json} is not {:?}", T::TYPE);
    assert_eq!(T::read(&json), Some(value));
}

#[test]
fn setting_values_round_trip_through_their_type() {
    round_trips(true);
    round_trips(-3_i64);
    round_trips(1.5_f64);
    round_trips("text".to_owned());
    round_trips(strings(&["a", "b"]));
    round_trips(vec![72_i64, 100]);
    round_trips(IntegerOrText::Integer(4));
    round_trips(IntegerOrText::Text("tabSize".into()));
}

#[test]
fn setting_values_reject_what_their_type_rejects() {
    fn agrees<T: SettingValue>(json: &Value) {
        assert_eq!(
            T::read(json).is_some(),
            T::TYPE.accepts(json),
            "{json} as {:?}",
            T::TYPE
        );
    }
    for json in [
        json!(null),
        json!(true),
        json!(4),
        json!(1.5),
        json!("text"),
        json!([]),
        json!(["a"]),
        json!([1]),
        json!(["a", 1]),
        json!([1.5]),
        json!({}),
    ] {
        agrees::<bool>(&json);
        agrees::<i64>(&json);
        agrees::<f64>(&json);
        agrees::<String>(&json);
        agrees::<Vec<String>>(&json);
        agrees::<Vec<i64>>(&json);
        agrees::<IntegerOrText>(&json);
    }
}

#[test]
fn native_defaults_read_back_through_their_typed_keys() {
    let store = SettingsStore::default();
    let context = SettingsScope::default();
    assert_eq!(store.value(FONT_SIZE, &context), 14.);
    assert_eq!(
        store.value(FONT_FAMILY, &context),
        crate::typography::DEFAULT_FAMILY
    );
    assert_eq!(
        store.value(FONT_FALLBACKS, &context),
        crate::typography::DEFAULT_FALLBACKS
    );
    assert_eq!(store.value(FONT_WEIGHT, &context), 400.);
    assert_eq!(store.value(FONT_LINE_HEIGHT, &context), 1.2);
    assert!(store.value(FONT_LIGATURES, &context));
    assert!(store.value(FONT_FEATURES, &context).is_empty());
    assert_eq!(store.value(EDITOR_TAB_SIZE, &context), 4);
    assert_eq!(
        store.value(EDITOR_INDENT_SIZE, &context),
        IntegerOrText::Text("tabSize".into())
    );
    assert!(store.value(EDITOR_INSERT_SPACES, &context));
    assert!(store.value(EDITOR_DETECT_INDENTATION, &context));
    assert!(store.value(EDITOR_AUTO_CLOSING_BRACKETS, &context));
    assert!(store.value(EDITOR_AUTO_SURROUND, &context));
    assert!(!store.value(EDITOR_SOFT_WRAP, &context));
    assert!(store.value(EDITOR_RULERS, &context).is_empty());
    assert!(store.value(EDITOR_SCROLL_BEYOND_LAST_LINE, &context));
    assert_eq!(store.value(EDITOR_LINE_NUMBERS, &context), "on");
    assert_eq!(store.value(EDITOR_RENDER_WHITESPACE, &context), "trailing");
    assert!(store.value(EDITOR_GUTTER, &context));
    assert!(store.value(EDITOR_FOLDING, &context));
    assert_eq!(store.value(EDITOR_FOLD_REVEAL_LINES, &context), 20);
    assert_eq!(
        store.value(EDITOR_SHOW_FOLDING_CONTROLS, &context),
        "mouseover"
    );
    assert_eq!(
        store.value(FILES_TRIM_TRAILING_WHITESPACE, &context),
        "modified"
    );
    assert!(store.value(FILES_INSERT_FINAL_NEWLINE, &context));
    assert_eq!(
        store.value(FILES_HIDDEN, &context),
        crate::files::DEFAULT_HIDDEN
    );
    assert!(store.value(FILES_IGNORED, &context).is_empty());
    assert!(store.value(FILES_RESPECT_GITIGNORE, &context));
    assert!(store.value(FILES_WATCH_DOCUMENTS, &context));
    assert!(store.value(FILES_AUTO_RELOAD, &context));
    assert!(store.value(FILES_AUTO_SAVE_ON_FOCUS_CHANGE, &context));
    assert!(store.value(FILES_AUTO_SAVE_ON_WINDOW_CHANGE, &context));
    assert_eq!(store.value(FILES_AUTO_SAVE_AFTER_DELAY, &context), 15000);
    assert_eq!(store.value(THEME_MODE, &context), "dark");
    assert_eq!(store.value(THEME_DARK, &context), "Knot Islands Dark");
    assert_eq!(store.value(THEME_LIGHT, &context), "Knot Islands Light");
    assert_eq!(store.value(ICONS_PACK, &context), "");
    assert_eq!(store.value(KEYMAP_PRESET, &context), "knot");
    assert!(store.value(WORKBENCH_PREVIEW_TABS, &context));
    assert!(store.value(WORKBENCH_RESTORE_VIEW_STATE, &context));
    assert!(store.value(WORKBENCH_TOOL_STRIPES, &context));
    assert!(store.value(STATUS_BAR_VISIBLE, &context));
    assert!(store.value(BREADCRUMBS_VISIBLE, &context));
    assert!(store.value(BREADCRUMBS_ICONS, &context));
    assert!(store.value(NOTIFICATIONS_POPUPS, &context));
    assert!(store.value(NOTIFICATIONS_SYSTEM, &context));
    assert!(store.value(TERMINAL_MOUSE_REPORTING_ENABLED, &context));
    assert!(store.value(COMPLETION_AUTO, &context));
    assert!(store.value(PICKER_RESTORE_QUERY, &context));
    assert_eq!(
        store.value(WORKBENCH_BOTTOM_DOCK_LAYOUT, &context),
        "contained"
    );
    assert!(store.value(STATUS_BAR_HIDDEN_ITEMS, &context).is_empty());
    assert_eq!(store.value(NOTIFICATIONS_POSITION, &context), "bottomRight");
    assert_eq!(store.value(NOTIFICATIONS_TIMEOUT, &context), 8.);
    assert_eq!(store.value(NOTIFICATIONS_MAX_VISIBLE, &context), 3);
    assert_eq!(store.value(MESSAGES_TIMEOUT, &context), 4.);
    assert_eq!(store.value(MESSAGES_PLACEMENT, &context), "editor");
    assert_eq!(store.value(TERMINAL_CURSOR_STYLE, &context), "block");
    assert_eq!(store.value(COMPLETION_STYLES, &context), ["prefix", "flex"]);
    assert_eq!(store.value(COMPLETION_DELAY, &context), 30);
    assert!(store.value(EXTENSIONS_DISABLED, &context).is_empty());
}

#[test]
fn typed_writes_replace_the_value_of_their_scope() {
    let mut store = SettingsStore::default();
    store.set_value(EDITOR_TAB_SIZE, 2, rust_editor());
    store.set_value(EDITOR_TAB_SIZE, 8, rust_editor());
    assert_eq!(store.value(EDITOR_TAB_SIZE, &rust_editor()), 8);
    assert_eq!(store.value(EDITOR_TAB_SIZE, &SettingsScope::default()), 4);
}
