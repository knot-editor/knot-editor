use super::*;
use crate::keys::Modifiers;
use knot_protocol::ExtensionId;
use knot_protocol::ExtensionKey;
use knot_protocol::ExtensionLifecycleId;

fn command(name: &str) -> Command {
    Command {
        name: name.into(),
        arguments: CommandArgumentValue::Null,
    }
}

fn resolved(registry: &BindingRegistry, key: &str, view: Option<&str>) -> Option<String> {
    match registry.resolve(&canonical_key(key).unwrap(), view) {
        Some(BindingResolution::Command(command)) => Some(command.name.to_string()),
        Some(BindingResolution::Unbound) => Some("<unbound>".into()),
        None => None,
    }
}

#[test]
fn extension_global_beats_editor_default_and_editor_unbind_leaves_terminal_binding() {
    let mut registry = BindingRegistry::new();
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(
            BindingOwner::Preset,
            "Cmd-C",
            Some("editor"),
            Some(command("copy")),
        )
        .unwrap();
    registry
        .set(
            BindingOwner::Preset,
            "Cmd-C",
            Some("terminal"),
            Some(command("terminal.copy")),
        )
        .unwrap();
    registry
        .set(personal, "Cmd-C", None, Some(command("personal.copy")))
        .unwrap();
    assert_eq!(
        resolved(&registry, "cmd-c", Some("editor")).as_deref(),
        Some("personal.copy")
    );
    registry
        .remove_in_context(personal, "cmd-c", None, None)
        .unwrap();
    registry
        .set(personal, "cmd-c", Some("editor"), None)
        .unwrap();
    assert_eq!(
        resolved(&registry, "cmd-c", Some("editor")).as_deref(),
        Some("<unbound>")
    );
    assert_eq!(
        resolved(&registry, "cmd-c", Some("terminal")).as_deref(),
        Some("terminal.copy")
    );
}

#[test]
fn owner_replacement_removal_and_lifecycle_cleanup_reveal_earlier_writes() {
    let mut registry = BindingRegistry::new();
    let extension = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(2),
        ExtensionLifecycleId::new(1),
    ));
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(3),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(BindingOwner::Preset, "cmd-a", None, Some(command("native")))
        .unwrap();
    registry
        .set(extension, "cmd-a", None, Some(command("first")))
        .unwrap();
    registry
        .set(extension, "cmd-a", None, Some(command("second")))
        .unwrap();
    assert_eq!(
        resolved(&registry, "cmd-a", Some("editor")).as_deref(),
        Some("second")
    );
    registry.set(personal, "cmd-a", None, None).unwrap();
    assert_eq!(
        resolved(&registry, "cmd-a", Some("editor")).as_deref(),
        Some("<unbound>")
    );
    assert!(registry.remove_owner(personal));
    assert_eq!(
        resolved(&registry, "cmd-a", None).as_deref(),
        Some("second")
    );
    assert!(registry.remove_owner(extension));
    assert_eq!(
        resolved(&registry, "cmd-a", None).as_deref(),
        Some("native")
    );
    assert!(!registry.remove_owner(extension));
}

#[test]
fn shadowed_writes_update_the_one_active_map_only_when_visible() {
    let mut registry = BindingRegistry::new();
    let extension = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(2),
        ExtensionLifecycleId::new(1),
    ));
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(3),
        ExtensionLifecycleId::new(1),
    ));
    assert!(
        registry
            .set(extension, "cmd-a", None, Some(command("extension")))
            .unwrap()
    );
    assert!(
        registry
            .set(personal, "cmd-a", None, Some(command("personal")))
            .unwrap()
    );
    // A native default beneath extension bindings leaves the active map
    // unchanged.
    assert!(
        !registry
            .set(BindingOwner::Preset, "cmd-a", None, Some(command("native")))
            .unwrap()
    );
    assert_eq!(registry.keys(), vec![canonical_key("cmd-a").unwrap()]);
    // A later write beats an earlier owner's, and removal reveals it again.
    assert!(
        registry
            .set(extension, "cmd-a", None, Some(command("updated")))
            .unwrap()
    );
    assert_eq!(
        resolved(&registry, "cmd-a", Some("editor")).as_deref(),
        Some("updated")
    );
    assert!(registry.remove_owner(extension));
    assert_eq!(
        resolved(&registry, "cmd-a", Some("editor")).as_deref(),
        Some("personal")
    );
    assert!(registry.remove_owner(personal));
    assert_eq!(
        resolved(&registry, "cmd-a", Some("editor")).as_deref(),
        Some("native")
    );
}

#[test]
fn later_extension_and_same_source_conflicts_follow_registration_order() {
    let mut registry = BindingRegistry::new();
    let first = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    let second = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(2),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(first, "cmd-z", None, Some(command("first")))
        .unwrap();
    registry
        .set(second, "cmd-z", None, Some(command("second")))
        .unwrap();
    assert_eq!(
        resolved(&registry, "cmd-z", Some("editor")).as_deref(),
        Some("second")
    );
    registry
        .set(first, "cmd-z", Some("editor"), Some(command("specific")))
        .unwrap();
    assert_eq!(
        resolved(&registry, "cmd-z", Some("editor")).as_deref(),
        Some("specific")
    );
    registry
        .set(first, "cmd-z", None, Some(command("latest")))
        .unwrap();
    assert_eq!(
        resolved(&registry, "cmd-z", Some("editor")).as_deref(),
        Some("specific")
    );
    assert_eq!(
        resolved(&registry, "cmd-z", Some("terminal")).as_deref(),
        Some("latest")
    );
}

#[test]
fn declared_kinds_and_sequences_are_validated_and_normalized() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Preset;
    assert_eq!(
        registry.set(owner, "", None, Some(command("x"))),
        Err(BindingError::Key)
    );
    assert_eq!(
        registry.set(owner, "cmd-foo-bar", None, Some(command("x"))),
        Err(BindingError::Key)
    );
    assert_eq!(
        registry.set(owner, "cmd-a", Some("unknown"), Some(command("x"))),
        Err(BindingError::View)
    );
    assert_eq!(
        registry.declare_extension_kind("editor"),
        Err(BindingError::View)
    );
    registry.declare_extension_kind("outline").unwrap();
    registry
        .set(
            owner,
            "Cmd-K Right",
            Some("outline"),
            Some(command("split")),
        )
        .unwrap();
    assert_eq!(
        registry.keys(),
        vec![if cfg!(target_os = "macos") {
            "cmd-k right"
        } else if cfg!(windows) {
            "win-k right"
        } else {
            "super-k right"
        }]
    );
    assert_eq!(
        resolved(&registry, "cmd-k right", Some("outline")).as_deref(),
        Some("split")
    );
    assert_eq!(resolved(&registry, "cmd-k right", Some("editor")), None);
}

#[test]
fn bar_is_a_native_view_kind_whose_keys_skip_editor_bindings() {
    let mut registry = BindingRegistry::new();
    assert_eq!(
        registry.declare_extension_kind("bar"),
        Err(BindingError::View)
    );
    let find = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    let preset = BindingOwner::Preset;
    registry
        .set(
            preset,
            "ctrl-a",
            Some("editor"),
            Some(command("line-start")),
        )
        .unwrap();
    registry
        .set(preset, "f5", None, Some(command("global")))
        .unwrap();
    registry
        .set_in_context(
            find,
            "enter",
            Some("bar"),
            Some("find"),
            Some(command("next")),
        )
        .unwrap();
    assert_eq!(
        matched(&registry, "ctrl-a", Some("bar"), &["find"]),
        (None, false)
    );
    assert_eq!(
        matched(&registry, "f5", Some("bar"), &["find"]),
        (Some("global".into()), false)
    );
    assert_eq!(
        matched(&registry, "enter", Some("bar"), &["find"]),
        (Some("next".into()), false)
    );
    assert_eq!(
        matched(&registry, "enter", Some("bar"), &["other"]),
        (None, false)
    );
    assert_eq!(
        matched(&registry, "enter", Some("editor"), &["find"]),
        (None, false)
    );
}

#[test]
fn bare_uppercase_key_preserves_implicit_shift() {
    let mut registry = BindingRegistry::new();
    registry
        .set(BindingOwner::Preset, "A", None, Some(command("shifted")))
        .unwrap();
    assert_eq!(registry.keys(), vec!["shift-a"]);
    assert_eq!(
        resolved(&registry, "shift-a", Some("editor")).as_deref(),
        Some("shifted")
    );
    assert_eq!(resolved(&registry, "a", Some("editor")), None);
}

fn typed(keys: &str) -> Vec<Keystroke> {
    keys.split_whitespace()
        .map(|key| Keystroke::parse(key).unwrap().with_simulated_text())
        .collect()
}

fn matched(
    registry: &BindingRegistry,
    keys: &str,
    view: Option<&str>,
    contexts: &[&str],
) -> (Option<String>, bool) {
    let result = registry.match_typed(&typed(keys), view, contexts, &|_| true);
    (
        result.exact.map(|command| command.name.to_string()),
        result.longer,
    )
}

#[test]
fn typed_keys_match_prefixes_only_where_a_binding_of_them_resolves() {
    let mut registry = BindingRegistry::new();
    registry.declare_extension_kind("outline").unwrap();
    registry
        .set(
            BindingOwner::Preset,
            "cmd-k right",
            Some("editor"),
            Some(command("split")),
        )
        .unwrap();
    registry
        .set(
            BindingOwner::Preset,
            "cmd-j",
            Some("outline"),
            Some(command("copy")),
        )
        .unwrap();
    assert_eq!(
        matched(&registry, "cmd-k", Some("editor"), &[]),
        (None, true)
    );
    assert_eq!(
        matched(&registry, "cmd-k right", Some("editor"), &[]),
        (Some("split".into()), false)
    );
    assert_eq!(
        matched(&registry, "cmd-k", Some("terminal"), &[]),
        (None, false)
    );
    assert_eq!(matched(&registry, "cmd-k", None, &[]), (None, false));
    assert_eq!(
        matched(&registry, "cmd-j", Some("outline"), &[]),
        (Some("copy".into()), false)
    );

    // A sequence bound in a context begins only where the context is on.
    let modal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set_in_context(
            modal,
            "z b",
            Some("editor"),
            Some("modal"),
            Some(command("bottom")),
        )
        .unwrap();
    assert_eq!(matched(&registry, "z", Some("editor"), &[]), (None, false));
    assert_eq!(
        matched(&registry, "z", Some("editor"), &["modal"]),
        (None, true)
    );
    assert_eq!(
        matched(&registry, "z b", Some("editor"), &["modal"]),
        (Some("bottom".into()), false)
    );
}

#[test]
fn unbound_keys_match_nothing_in_their_scope() {
    let mut registry = BindingRegistry::new();
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(0),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(BindingOwner::Preset, "cmd-n", None, Some(command("new")))
        .unwrap();
    registry
        .set(personal, "cmd-n", Some("editor"), None)
        .unwrap();
    assert_eq!(
        matched(&registry, "cmd-n", None, &[]),
        (Some("new".into()), false)
    );
    assert_eq!(
        matched(&registry, "cmd-n", Some("terminal"), &[]),
        (Some("new".into()), false)
    );
    assert_eq!(
        matched(&registry, "cmd-n", Some("editor"), &[]),
        (None, false)
    );
}

#[test]
fn a_typed_character_matches_the_binding_of_that_character() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(owner, "?", None, Some(command("help")))
        .unwrap();
    registry
        .set(owner, "shift-a", None, Some(command("upper")))
        .unwrap();
    let question = Keystroke {
        key: "/".into(),
        modifiers: Modifiers::shift(),
        key_char: Some("?".into()),
    };
    assert_eq!(
        registry
            .match_typed(&[question], None, &[], &|_| true)
            .exact
            .map(|c| c.name.to_string()),
        Some("help".into())
    );
    assert_eq!(
        matched(&registry, "shift-a", None, &[]),
        (Some("upper".into()), false)
    );
}

#[test]
fn batch_is_ordered_atomic_and_reports_only_effective_changes() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(0),
        ExtensionLifecycleId::new(1),
    ));
    let set = |name: &str| KeybindingMutation::Set {
        key: "cmd-c".into(),
        view: None,
        context: None,
        command: Some(command(name)),
    };
    assert!(
        registry
            .apply_batch(owner, &[set("first"), set("second")])
            .unwrap()
    );
    assert_eq!(
        resolved(&registry, "cmd-c", None).as_deref(),
        Some("second")
    );
    assert!(
        !registry
            .apply_batch(owner, &[set("temporary"), set("second")])
            .unwrap()
    );
    let error = registry
        .apply_batch(
            owner,
            &[
                set("uncommitted"),
                KeybindingMutation::Set {
                    key: "bad-modifier-key".into(),
                    view: None,
                    context: None,
                    command: Some(command("invalid")),
                },
            ],
        )
        .unwrap_err();
    assert!(error.contains("operation 2"));
    assert_eq!(
        resolved(&registry, "cmd-c", None).as_deref(),
        Some("second")
    );
    assert!(
        registry
            .apply_batch(
                owner,
                &[KeybindingMutation::Remove {
                    key: "cmd-c".into(),
                    view: None,
                    context: None,
                }],
            )
            .unwrap()
    );
    assert_eq!(resolved(&registry, "cmd-c", None), None);
}

#[test]
fn shown_bindings_prefer_short_view_scoped_and_latest_bindings() {
    let mut registry = BindingRegistry::new();
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    for (owner, key, view, name) in [
        (BindingOwner::Preset, "ctrl-k ctrl-s", None, "file.save"),
        (BindingOwner::Preset, "ctrl-s", None, "file.save"),
        (BindingOwner::Preset, "ctrl-b", None, "first"),
        (BindingOwner::Preset, "ctrl-e", None, "first"),
        (BindingOwner::Preset, "ctrl-c", None, "copy"),
        (
            BindingOwner::Preset,
            "ctrl-c",
            Some("terminal"),
            "terminal.copy",
        ),
        (personal, "ctrl-j", Some("editor"), "editor.only"),
    ] {
        registry.set(owner, key, view, Some(command(name))).unwrap();
    }
    registry
        .set(
            personal,
            "ctrl-g",
            None,
            Some(Command {
                name: "with.arguments".into(),
                arguments: CommandArgumentValue::String("x".into()),
            }),
        )
        .unwrap();

    let editor = registry.shown_bindings(Some("editor"));
    assert_eq!(editor["file.save"], "ctrl-s");
    // Equal length: the later write wins.
    assert_eq!(editor["first"], "ctrl-e");
    assert_eq!(editor["copy"], "ctrl-c");
    assert_eq!(editor["editor.only"], "ctrl-j");
    assert!(!editor.contains_key("with.arguments"));

    let terminal = registry.shown_bindings(Some("terminal"));
    assert_eq!(terminal["terminal.copy"], "ctrl-c");
    assert!(!terminal.contains_key("copy"));
    assert!(!terminal.contains_key("editor.only"));
}

#[test]
fn keys_display_in_platform_style() {
    for (key, mac, other) in [
        ("cmd-shift-p", "⇧⌘P", "Shift+Super+P"),
        ("cmd-k right", "⌘K →", "Super+K Right"),
        ("ctrl-alt-enter", "⌃⌥↩", "Ctrl+Alt+Enter"),
        ("ctrl-k ctrl-s", "⌃K ⌃S", "Ctrl+K Ctrl+S"),
        ("f5", "F5", "F5"),
        ("ctrl-space", "⌃Space", "Ctrl+Space"),
        ("shift shift", "⇧⇧", "Shift Shift"),
        ("ctrl ctrl-k", "⌃ ⌃K", "Ctrl Ctrl+K"),
        ("alt", "⌥", "Alt"),
    ] {
        let canonical = canonical_key(key).unwrap();
        assert_eq!(display_key_for(&canonical, true), mac, "{key}");
        if !cfg!(windows) {
            assert_eq!(display_key_for(&canonical, false), other, "{key}");
        }
    }
}

fn preset(name: &str, bindings: &[(&str, Option<&str>, Option<&str>)]) -> KeymapPreset {
    KeymapPreset {
        name: name.into(),
        title: name.to_uppercase(),
        bindings: bindings
            .iter()
            .map(|&(key, command, view)| PresetBinding {
                key: key.into(),
                command: command.map(self::command),
                view: view.map(ToOwned::to_owned),
                context: None,
            })
            .collect(),
    }
}

fn preset_owner(lifecycle: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(lifecycle))
}

#[test]
fn latest_preset_registration_wins_and_removal_reveals_the_previous_one() {
    let mut presets = PresetRegistry::new(Vec::new(), Platform::MacOs);
    let first = presets.register(
        preset_owner(1),
        preset("emacs", &[("ctrl-x ctrl-s", Some("first"), None)]),
    );
    presets.register(
        preset_owner(2),
        preset("emacs", &[("ctrl-x ctrl-s", Some("second"), None)]),
    );
    presets.register(preset_owner(2), preset("vscode", &[]));
    let command_of = |presets: &PresetRegistry| {
        presets.get("emacs").unwrap().bindings[0]
            .command
            .clone()
            .unwrap()
            .name
            .to_string()
    };
    assert_eq!(command_of(&presets), "second");
    assert_eq!(
        presets
            .list()
            .into_iter()
            .map(|info| (info.name, info.title))
            .collect::<Vec<_>>(),
        [
            ("emacs".to_owned(), "EMACS".to_owned()),
            ("knot".to_owned(), "Knot".to_owned()),
            ("vscode".to_owned(), "VSCODE".to_owned()),
        ]
    );
    presets.remove_lifecycle(preset_owner(2));
    assert_eq!(command_of(&presets), "first");
    assert!(presets.get("vscode").is_none());
    assert!(!presets.unregister(preset_owner(2), first));
    assert!(presets.unregister(preset_owner(1), first));
    assert!(presets.get("emacs").is_none());
}

#[test]
fn knot_is_native_and_the_fallback_for_unknown_selections() {
    let native = vec![PresetBinding::new(
        "cmd-k".into(),
        Some("knot.command"),
        None,
    )];
    let mut presets = PresetRegistry::new(native.clone(), Platform::MacOs);
    let knot = presets.get(KNOT_PRESET).unwrap();
    assert_eq!(knot.bindings, native);
    assert_eq!(
        presets.select("missing".into(), false),
        Some(native.clone())
    );
    assert_eq!(presets.select("missing".into(), false), None);
    assert_eq!(presets.select("missing".into(), true), Some(native));
}

#[test]
fn a_preset_argument_names_the_binding_that_is_wrong() {
    use knot_protocol::{arguments::decode_test_value, declarations::DecodeError};
    use serde_json::json;
    let decode = |name: &str, binding: serde_json::Value| {
        decode_test_value::<KeymapPreset>(
            &json!({ "name": name, "title": "Title", "bindings": [binding] }),
        )
    };
    let good = json!({ "key": "cmd-x", "command": null, "view": "editor" });
    assert_eq!(
        decode("good", good.clone()).unwrap().bindings,
        preset("good", &[("cmd-x", None, Some("editor"))]).bindings
    );
    assert_eq!(
        decode("good", json!({ "key": "cmd-x", "command": "x" })),
        decode(
            "good",
            json!({ "key": "cmd-x", "command": { "name": "x" } })
        ),
    );
    for (name, binding, expected) in [
        (
            KNOT_PRESET,
            good.clone(),
            "name must not be knot, which cannot be replaced",
        ),
        ("", good, "name must not be empty"),
        (
            "bad",
            json!({ "key": "bad-modifier-key", "command": "x" }),
            "bindings[0].key must be a valid key sequence",
        ),
        (
            "bad",
            json!({ "key": "cmd-x", "command": "" }),
            "bindings[0].command.name must not be empty",
        ),
        (
            "bad",
            json!({ "key": "cmd-x" }),
            "bindings[0].command is required",
        ),
        (
            "bad",
            json!({ "key": "cmd-x", "command": 1 }),
            "bindings[0].command must be a name, { name, arguments } or null",
        ),
    ] {
        let Err(DecodeError::Field(error)) = decode(name, binding) else {
            panic!("expected: {expected}");
        };
        assert_eq!(error.to_string(), expected);
    }
}

#[test]
fn replacing_the_preset_keeps_extension_bindings_on_top_and_skips_unknown_views() {
    let mut registry = BindingRegistry::new();
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry.replace_preset(
        &preset(
            "a",
            &[
                ("cmd-s", Some("save"), None),
                ("cmd-j", Some("preset.j"), None),
            ],
        )
        .bindings,
    );
    registry
        .set(personal, "cmd-j", None, Some(command("personal.j")))
        .unwrap();
    assert!(
        registry.replace_preset(
            &preset(
                "b",
                &[
                    ("cmd-r", Some("run"), None),
                    ("cmd-j", Some("other.j"), None),
                    ("cmd-o", Some("outline.open"), Some("example.outline")),
                ],
            )
            .bindings
        )
    );
    assert_eq!(resolved(&registry, "cmd-s", None), None);
    assert_eq!(resolved(&registry, "cmd-r", None).as_deref(), Some("run"));
    assert_eq!(
        resolved(&registry, "cmd-j", None).as_deref(),
        Some("personal.j")
    );
    assert_eq!(resolved(&registry, "cmd-o", Some("example.outline")), None);
    assert!(
        !registry.replace_preset(
            &preset(
                "b",
                &[
                    ("cmd-r", Some("run"), None),
                    ("cmd-j", Some("other.j"), None)
                ],
            )
            .bindings
        )
    );
}

#[test]
fn listing_names_each_slot_and_the_owner_that_overrides_it() {
    let mut registry = BindingRegistry::new();
    let package = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry.replace_preset(
        &preset(
            "p",
            &[
                ("ctrl-s", Some("save"), None),
                ("ctrl-c", Some("copy"), None),
                ("ctrl-k", Some("kill"), Some("editor")),
            ],
        )
        .bindings,
    );
    registry
        .set(package, "ctrl-s", None, Some(command("package.save")))
        .unwrap();
    registry
        .set(package, "ctrl-c", Some("terminal"), None)
        .unwrap();
    let rows = registry
        .listing()
        .into_iter()
        .map(|row| {
            (
                row.key,
                row.view,
                row.owner,
                row.command.map(|command| command.name.to_string()),
                row.shadowed_by,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (
                "ctrl-c".into(),
                None,
                BindingOwner::Preset,
                Some("copy".into()),
                None
            ),
            (
                "ctrl-c".into(),
                Some("terminal".into()),
                package,
                None,
                None
            ),
            (
                "ctrl-k".into(),
                Some("editor".into()),
                BindingOwner::Preset,
                Some("kill".into()),
                None
            ),
            (
                "ctrl-s".into(),
                None,
                package,
                Some("package.save".into()),
                None
            ),
            (
                "ctrl-s".into(),
                None,
                BindingOwner::Preset,
                Some("save".into()),
                Some(package)
            ),
        ]
    );
}

fn resolved_in(
    registry: &BindingRegistry,
    key: &str,
    view: Option<&str>,
    contexts: &[&str],
) -> Option<String> {
    match registry.resolve_in(&canonical_key(key).unwrap(), view, contexts) {
        Some(BindingResolution::Command(command)) => Some(command.name.to_string()),
        Some(BindingResolution::Unbound) => Some("<unbound>".into()),
        None => None,
    }
}

#[test]
fn an_extensions_context_slot_beats_the_presets_of_the_same_scope() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set_in_context(
            owner,
            "f",
            Some("editor"),
            Some("diff"),
            Some(command("extension")),
        )
        .unwrap();
    // The preset is written later, as it is when startup completes.
    registry
        .set_in_context(
            BindingOwner::Preset,
            "f",
            Some("editor"),
            Some("diff"),
            Some(command("preset")),
        )
        .unwrap();
    assert_eq!(
        resolved_in(&registry, "f", Some("editor"), &["diff"]).as_deref(),
        Some("extension")
    );
}

#[test]
fn the_completion_context_outranks_an_extensions_context_while_it_shows() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set_in_context(
            BindingOwner::Preset,
            "escape",
            Some("editor"),
            Some("completion"),
            Some(command("dismiss")),
        )
        .unwrap();
    registry
        .set_in_context(
            owner,
            "escape",
            Some("editor"),
            Some("vim.insert"),
            Some(command("leave-insert")),
        )
        .unwrap();
    assert_eq!(
        resolved_in(
            &registry,
            "escape",
            Some("editor"),
            &["vim.insert", "completion"]
        )
        .as_deref(),
        Some("dismiss")
    );
    assert_eq!(
        resolved_in(&registry, "escape", Some("editor"), &["vim.insert"]).as_deref(),
        Some("leave-insert")
    );
}

#[test]
fn the_line_action_context_outranks_an_extensions_context_but_not_completion() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    for (owner, context, name) in [
        (BindingOwner::Preset, "lineAction", "run"),
        (BindingOwner::Preset, "completion", "accept"),
        (owner, "vim.normal", "down"),
    ] {
        registry
            .set_in_context(
                owner,
                "enter",
                Some("editor"),
                Some(context),
                Some(command(name)),
            )
            .unwrap();
    }
    let resolved = |contexts: &[&str]| resolved_in(&registry, "enter", Some("editor"), contexts);
    assert_eq!(
        resolved(&["lineAction", "vim.normal"]).as_deref(),
        Some("run")
    );
    assert_eq!(
        resolved(&["completion", "lineAction", "vim.normal"]).as_deref(),
        Some("accept")
    );
    assert_eq!(resolved(&["vim.normal"]).as_deref(), Some("down"));
}

#[test]
fn context_slots_win_by_fact_count_then_latest_write() {
    let mut registry = BindingRegistry::new();
    let modal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    let other = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(2),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(
            BindingOwner::Preset,
            "h",
            Some("editor"),
            Some(command("preset")),
        )
        .unwrap();
    registry
        .set_in_context(
            modal,
            "h",
            Some("editor"),
            Some("normal"),
            Some(command("left")),
        )
        .unwrap();
    // Written later but requiring fewer facts.
    registry
        .set(other, "h", Some("editor"), Some(command("view")))
        .unwrap();
    registry
        .set(other, "h", None, Some(command("global")))
        .unwrap();
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &["normal"]).as_deref(),
        Some("left")
    );
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &[]).as_deref(),
        Some("view")
    );
    assert_eq!(
        resolved_in(&registry, "h", Some("terminal"), &["normal"]).as_deref(),
        Some("global")
    );
    // Among context slots of a view holding both contexts, the latest wins.
    registry
        .set_in_context(
            other,
            "h",
            Some("editor"),
            Some("visual"),
            Some(command("extend")),
        )
        .unwrap();
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &["normal", "visual"]).as_deref(),
        Some("extend")
    );
    registry
        .set_in_context(
            modal,
            "h",
            Some("editor"),
            Some("normal"),
            Some(command("left again")),
        )
        .unwrap();
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &["normal", "visual"]).as_deref(),
        Some("left again")
    );
    // A context slot masks with null, and teardown reveals the earlier write.
    registry
        .set_in_context(other, "h", Some("editor"), Some("normal"), None)
        .unwrap();
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &["normal"]).as_deref(),
        Some("<unbound>")
    );
    assert!(registry.remove_owner(other));
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &["normal"]).as_deref(),
        Some("left again")
    );
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &[]).as_deref(),
        Some("preset")
    );
    assert!(
        registry
            .remove_in_context(modal, "h", Some("editor"), Some("normal"))
            .unwrap()
    );
    assert_eq!(
        resolved_in(&registry, "h", Some("editor"), &["normal"]).as_deref(),
        Some("preset")
    );
}

#[test]
fn a_context_needs_a_view_and_a_name() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    for (view, context) in [(None, "normal"), (Some("editor"), "")] {
        assert_eq!(
            registry.set_in_context(owner, "h", view, Some(context), Some(command("left"))),
            Err(BindingError::Context)
        );
    }
    let error = registry
        .apply_batch(
            owner,
            &[KeybindingMutation::Set {
                key: "h".into(),
                view: None,
                context: Some("normal".into()),
                command: Some(command("left")),
            }],
        )
        .unwrap_err();
    assert!(error.contains("needs a view"), "{error}");
}

#[test]
fn context_slots_beat_an_unbinding_of_their_view_and_list_unshadowed() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set_in_context(
            owner,
            "h",
            Some("editor"),
            Some("normal"),
            Some(command("left")),
        )
        .unwrap();
    registry
        .set(owner, "h", None, Some(command("global")))
        .unwrap();
    registry.set(owner, "h", Some("editor"), None).unwrap();
    assert_eq!(matched(&registry, "h", Some("editor"), &[]), (None, false));
    assert_eq!(
        matched(&registry, "h", Some("editor"), &["normal"]),
        (Some("left".into()), false)
    );
    assert_eq!(
        matched(&registry, "h", None, &[]),
        (Some("global".into()), false)
    );
    let listing = registry.listing();
    let context_slot = listing
        .iter()
        .find(|binding| binding.context.as_deref() == Some("normal"))
        .unwrap();
    assert_eq!(context_slot.shadowed_by, None);
    assert!(
        listing
            .iter()
            .filter(|binding| binding.context.is_none() && binding.view.is_some())
            .all(|binding| binding.shadowed_by.is_none())
    );
}

#[test]
fn text_bindings_win_by_fact_count_then_latest_write_and_mask_with_null() {
    let mut registry = BindingRegistry::new();
    let modal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    let other = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(2),
        ExtensionLifecycleId::new(1),
    ));
    let name = |command: Option<CommandName>| command.map(|name| name.to_string());
    assert_eq!(
        registry.resolve_text("editor", &["normal"], &|_| true),
        None
    );
    registry
        .set_text(
            modal,
            Some("editor"),
            Some("normal"),
            Some("normal.text".into()),
        )
        .unwrap();
    registry
        .set_text(other, Some("editor"), None, Some("editor.text".into()))
        .unwrap();
    assert_eq!(
        name(registry.resolve_text("editor", &["normal"], &|_| true)).as_deref(),
        Some("normal.text")
    );
    assert_eq!(
        name(registry.resolve_text("editor", &[], &|_| true)).as_deref(),
        Some("editor.text")
    );
    // Null masks the lower binding, so the view types natively.
    registry
        .set_text(other, Some("editor"), Some("normal"), None)
        .unwrap();
    assert_eq!(
        registry.resolve_text("editor", &["normal"], &|_| true),
        None
    );
    let listing = registry.listing();
    let text_rows = listing.iter().filter(|binding| binding.text).count();
    assert_eq!(text_rows, 3);
    assert!(listing.iter().any(|binding| binding.text
        && binding.owner == modal
        && binding.shadowed_by == Some(other)));
    // Teardown reveals the earlier write; removal is per scope.
    assert!(!registry.remove_owner(other));
    assert_eq!(
        name(registry.resolve_text("editor", &["normal"], &|_| true)).as_deref(),
        Some("normal.text")
    );
    registry
        .remove_text(modal, Some("editor"), Some("normal"))
        .unwrap();
    assert_eq!(
        registry.resolve_text("editor", &["normal"], &|_| true),
        None
    );
    assert!(registry.listing().is_empty());
}

#[test]
fn text_binding_batches_validate_scope_and_command() {
    let mut registry = BindingRegistry::new();
    let owner = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    for (view, context, command, expected) in [
        (None, Some("normal"), Some("t"), "needs a view"),
        (Some("unknown"), None, Some("t"), "unknown view kind"),
        (Some("editor"), None, Some(""), "command name is empty"),
    ] {
        let error = registry
            .apply_batch(
                owner,
                &[KeybindingMutation::SetText {
                    view: view.map(Into::into),
                    context: context.map(Into::into),
                    command: command.map(Into::into),
                }],
            )
            .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    assert!(
        !registry
            .apply_batch(
                owner,
                &[KeybindingMutation::SetText {
                    view: Some("editor".into()),
                    context: None,
                    command: Some("t".into()),
                }],
            )
            .unwrap()
    );
    assert!(registry.resolve_text("editor", &[], &|_| true).is_some());
}

#[test]
fn scoped_matching_ignores_global_bindings() {
    let mut registry = BindingRegistry::new();
    assert_eq!(
        registry.declare_extension_kind("picker"),
        Err(BindingError::View)
    );
    let preset = BindingOwner::Preset;
    registry
        .set(preset, "tab", Some("picker"), Some(command("next-tab")))
        .unwrap();
    registry
        .set(preset, "cmd-n", None, Some(command("new")))
        .unwrap();
    let scoped = |keys: &str, view: &str| {
        let result = registry.match_typed_scoped(&typed(keys), view, &[], &|_| true);
        result.exact.map(|command| command.name.to_string())
    };
    assert_eq!(scoped("tab", "picker").as_deref(), Some("next-tab"));
    assert_eq!(scoped("tab", "editor"), None);
    assert_eq!(scoped("cmd-n", "picker"), None);
    assert_eq!(
        matched(&registry, "cmd-n", Some("picker"), &[]),
        (Some("new".into()), false)
    );
}

fn matched_unless(
    registry: &BindingRegistry,
    keys: &str,
    view: Option<&str>,
    contexts: &[&str],
    unavailable: &[&str],
) -> (Option<String>, bool) {
    let available = |command: &Command| !unavailable.contains(&command.name.as_ref());
    let result = registry.match_typed(&typed(keys), view, contexts, &available);
    (
        result.exact.map(|command| command.name.to_string()),
        result.longer,
    )
}

#[test]
fn a_binding_of_an_unavailable_command_falls_through_to_the_next_ranked_one() {
    let mut registry = BindingRegistry::new();
    let modal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(0),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(BindingOwner::Preset, "cmd-j", None, Some(command("global")))
        .unwrap();
    registry
        .set(
            BindingOwner::Preset,
            "cmd-j",
            Some("editor"),
            Some(command("editor")),
        )
        .unwrap();
    registry
        .set_in_context(
            modal,
            "cmd-j",
            Some("editor"),
            Some("modal"),
            Some(command("modal")),
        )
        .unwrap();
    let in_modal = |registry: &BindingRegistry, unavailable: &[&str]| {
        matched_unless(registry, "cmd-j", Some("editor"), &["modal"], unavailable).0
    };
    assert_eq!(in_modal(&registry, &[]).as_deref(), Some("modal"));
    assert_eq!(in_modal(&registry, &["modal"]).as_deref(), Some("editor"));
    assert_eq!(
        in_modal(&registry, &["modal", "editor"]).as_deref(),
        Some("global")
    );
    assert_eq!(in_modal(&registry, &["modal", "editor", "global"]), None);
    assert_eq!(
        matched_unless(&registry, "cmd-j", Some("terminal"), &[], &["editor"]).0,
        Some("global".into())
    );

    // An unbinding ends the search: nothing below it gets the key.
    registry
        .set(personal, "cmd-j", Some("editor"), None)
        .unwrap();
    assert_eq!(in_modal(&registry, &["modal"]), None);
}

#[test]
fn an_unavailable_command_does_not_begin_a_sequence_and_a_lower_one_does() {
    let mut registry = BindingRegistry::new();
    let preset = BindingOwner::Preset;
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(0),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(preset, "cmd-k a", None, Some(command("long")))
        .unwrap();
    registry
        .set(preset, "cmd-k", None, Some(command("short")))
        .unwrap();
    registry
        .set(personal, "cmd-k b", Some("editor"), Some(command("scoped")))
        .unwrap();
    assert_eq!(
        matched_unless(&registry, "cmd-k", Some("editor"), &[], &[]),
        (Some("short".into()), true)
    );
    // With every binding of the sequences unavailable, only the short one
    // is left, and nothing is pending.
    assert_eq!(
        matched_unless(&registry, "cmd-k", Some("editor"), &[], &["long", "scoped"]),
        (Some("short".into()), false)
    );
    assert_eq!(
        matched_unless(&registry, "cmd-k", Some("editor"), &[], &["short"]),
        (None, true)
    );
    assert_eq!(
        matched_unless(
            &registry,
            "cmd-k",
            Some("editor"),
            &[],
            &["short", "long", "scoped"]
        ),
        (None, false)
    );
    assert_eq!(
        matched_unless(&registry, "cmd-k a", Some("editor"), &[], &["long"]),
        (None, false)
    );
}

#[test]
fn scoped_matching_falls_through_among_scoped_bindings_only() {
    let mut registry = BindingRegistry::new();
    let preset = BindingOwner::Preset;
    let personal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(0),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set(preset, "tab", Some("picker"), Some(command("preset-tab")))
        .unwrap();
    registry
        .set(
            personal,
            "tab",
            Some("picker"),
            Some(command("personal-tab")),
        )
        .unwrap();
    registry
        .set(preset, "tab", None, Some(command("global-tab")))
        .unwrap();
    let scoped = |unavailable: &[&str]| {
        let available = |command: &Command| !unavailable.contains(&command.name.as_ref());
        registry
            .match_typed_scoped(&typed("tab"), "picker", &[], &available)
            .exact
            .map(|command| command.name.to_string())
    };
    assert_eq!(scoped(&[]).as_deref(), Some("personal-tab"));
    assert_eq!(scoped(&["personal-tab"]).as_deref(), Some("preset-tab"));
    assert_eq!(scoped(&["personal-tab", "preset-tab"]), None);
}

#[test]
fn text_bindings_fall_through_past_unavailable_commands() {
    let mut registry = BindingRegistry::new();
    let modal = BindingOwner::Extension(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    registry
        .set_text(modal, Some("editor"), None, Some("editor.text".into()))
        .unwrap();
    registry
        .set_text(
            modal,
            Some("editor"),
            Some("normal"),
            Some("normal.text".into()),
        )
        .unwrap();
    let resolve = |unavailable: &[&str]| {
        registry
            .resolve_text("editor", &["normal"], &|name| {
                !unavailable.contains(&name.as_ref())
            })
            .map(|name| name.to_string())
    };
    assert_eq!(resolve(&[]).as_deref(), Some("normal.text"));
    assert_eq!(resolve(&["normal.text"]).as_deref(), Some("editor.text"));
    assert_eq!(resolve(&["normal.text", "editor.text"]), None);
}

#[test]
fn selecting_a_preset_unbinds_global_control_letters_in_terminals_except_on_macos() {
    let bindings = vec![
        PresetBinding::new("ctrl-r".into(), Some("derived.run"), None),
        PresetBinding::new("ctrl-r".into(), Some("derived.editor-run"), Some("editor")),
        PresetBinding::new("ctrl-p".into(), Some("workspace.go-to-file"), None),
        PresetBinding::new("ctrl-tab".into(), Some("derived.tab"), None),
    ];
    let selected = |platform| {
        let mut presets = PresetRegistry::new(Vec::new(), platform);
        presets.register(
            preset_owner(1),
            KeymapPreset {
                name: "derived".into(),
                title: "Derived".into(),
                bindings: bindings.clone(),
            },
        );
        let selected = presets.select("derived".into(), false).unwrap();
        let mut registry = BindingRegistry::new();
        registry.replace_preset(&selected);
        (selected, registry)
    };
    assert_eq!(selected(Platform::MacOs).0, bindings);
    for platform in [Platform::Windows, Platform::Linux] {
        let (_, registry) = selected(platform);
        assert_eq!(
            resolved(&registry, "ctrl-r", Some("terminal")).as_deref(),
            Some("<unbound>")
        );
        assert_eq!(
            resolved(&registry, "ctrl-r", Some("editor")).as_deref(),
            Some("derived.editor-run")
        );
        assert_eq!(
            resolved(&registry, "ctrl-p", Some("terminal")).as_deref(),
            Some("workspace.go-to-file")
        );
        assert_eq!(
            resolved(&registry, "ctrl-tab", Some("terminal")).as_deref(),
            Some("derived.tab")
        );
        assert!(resolved(&registry, "ctrl-shift-c", Some("terminal")).is_some());
    }
}

#[test]
fn the_knot_preset_is_returned_without_the_pass_through() {
    let native = vec![PresetBinding::new("ctrl-r".into(), Some("knot.run"), None)];
    let mut presets = PresetRegistry::new(native.clone(), Platform::Linux);
    assert_eq!(presets.get(KNOT_PRESET).unwrap().bindings, native);
    assert!(presets.select(KNOT_PRESET.into(), false).unwrap().len() > native.len());
}

#[test]
fn limited_matching_keeps_scoped_bindings_and_only_the_accepted_global_ones() {
    let mut registry = BindingRegistry::new();
    let preset = BindingOwner::Preset;
    registry
        .set(preset, "cmd-q", None, Some(command("quit")))
        .unwrap();
    registry
        .set(preset, "cmd-w", None, Some(command("close-tab")))
        .unwrap();
    registry
        .set(preset, "cmd-z", Some("editor"), Some(command("undo")))
        .unwrap();
    registry
        .set(
            preset,
            "cmd-w",
            Some("editor"),
            Some(command("close-editor")),
        )
        .unwrap();
    let limited = |keys: &str, view: &str| {
        registry
            .match_typed_limited(
                &typed(keys),
                Some(view),
                &[],
                &|command| command.name.as_ref() == "quit",
                &|_| true,
            )
            .exact
            .map(|command| command.name.to_string())
    };
    assert_eq!(limited("cmd-q", "controls").as_deref(), Some("quit"));
    assert_eq!(limited("cmd-w", "controls"), None);
    assert_eq!(limited("cmd-z", "editor").as_deref(), Some("undo"));
    assert_eq!(limited("cmd-w", "editor").as_deref(), Some("close-editor"));
}

#[test]
fn preset_spec_expands_secondary_and_derives_per_platform_from_knot_base() {
    let knot_mac = vec![
        PresetBinding::new("cmd-d".into(), Some("vcs.showChanges"), Some("editor")),
        PresetBinding::new("alt-cmd-f".into(), Some("editor.replace"), Some("editor")),
        PresetBinding::new(
            "shift-alt-up".into(),
            Some("editor.move-lines-up"),
            Some("editor"),
        ),
        PresetBinding::new("cmd-[".into(), Some("workbench.back"), None),
        PresetBinding::new("cmd-s".into(), Some("file.save"), None),
        PresetBinding::new(
            "enter".into(),
            Some("editor.insert-newline"),
            Some("editor"),
        ),
        PresetBinding::new("enter".into(), Some("completion.accept"), Some("editor"))
            .in_context("completion"),
    ];
    let knot_linux = vec![
        PresetBinding::new("ctrl-d".into(), Some("vcs.showChanges"), Some("editor")),
        PresetBinding::new(
            "shift-alt-up".into(),
            Some("editor.move-lines-up"),
            Some("editor"),
        ),
        PresetBinding::new("ctrl-[".into(), Some("workbench.back"), None),
        PresetBinding::new("ctrl-q".into(), Some("application.quit"), None),
    ];
    let spec: KeymapPresetSpec = serde_json::from_str(
        r#"{
            "name": "vscode",
            "title": "VS Code",
            "base": "knot",
            "bindings": [
                { "key": "secondary-d", "command": null, "view": "editor" },
                { "key": "secondary-[", "command": "editor.outdent-lines", "view": "editor" },
                { "key": "secondary-[", "command": null },
                { "key": "shift-alt-up", "command": "editor.copy-lines-up", "view": "editor" }
            ],
            "macos": [
                { "key": "cmd-alt-f", "command": null, "view": "editor" },
                { "key": "ctrl--", "command": { "name": "workbench.back", "arguments": { "steps": 1 } } }
            ],
            "windows": [
                { "key": "ctrl-q", "command": null }
            ],
            "linux": [
                { "key": "shift-alt-up", "command": null, "view": "editor" },
                { "key": "ctrl-shift-alt-up", "command": "editor.copy-lines-up", "view": "editor" }
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(spec.invalid_value(), None);

    let command_in =
        |preset: &KeymapPreset, key: &str, view: Option<&str>, context: Option<&str>| {
            let canonical = canonical_key(key).unwrap();
            let matches = preset
                .bindings
                .iter()
                .filter(|binding| {
                    canonical_key(&binding.key).ok().as_deref() == Some(canonical.as_str())
                        && binding.view.as_deref() == view
                        && binding.context.as_deref() == context
                })
                .collect::<Vec<_>>();
            assert!(matches.len() <= 1, "duplicate slot for {key}: {matches:?}");
            matches
                .first()
                .and_then(|binding| binding.command.as_ref())
                .map(|command| command.name.to_string())
        };

    let mac = spec.resolve(&knot_mac, Platform::MacOs);
    assert_eq!(mac.name, "vscode");
    assert_eq!(mac.title, "VS Code");
    assert_eq!(command_in(&mac, "cmd-d", Some("editor"), None), None);
    // Canonical modifier matching replaces `alt-cmd-f` with `cmd-alt-f`.
    assert_eq!(command_in(&mac, "cmd-alt-f", Some("editor"), None), None);
    assert_eq!(command_in(&mac, "cmd-[", None, None), None);
    assert_eq!(
        command_in(&mac, "cmd-[", Some("editor"), None).as_deref(),
        Some("editor.outdent-lines")
    );
    assert_eq!(
        command_in(&mac, "shift-alt-up", Some("editor"), None).as_deref(),
        Some("editor.copy-lines-up")
    );
    assert_eq!(
        command_in(&mac, "cmd-s", None, None).as_deref(),
        Some("file.save")
    );
    assert_eq!(
        command_in(&mac, "enter", Some("editor"), Some("completion")).as_deref(),
        Some("completion.accept")
    );
    let back = mac
        .bindings
        .iter()
        .find(|binding| binding.key == "ctrl--")
        .unwrap();
    assert_eq!(
        back.command,
        Some(Command {
            name: "workbench.back".into(),
            arguments: serde_json::from_str(r#"{"steps":1}"#).unwrap(),
        })
    );

    let linux = spec.resolve(&knot_linux, Platform::Linux);
    assert_eq!(command_in(&linux, "ctrl-d", Some("editor"), None), None);
    // Platform-specific null overrides shared `bindings`.
    assert_eq!(
        command_in(&linux, "shift-alt-up", Some("editor"), None),
        None
    );
    assert_eq!(
        command_in(&linux, "ctrl-shift-alt-up", Some("editor"), None).as_deref(),
        Some("editor.copy-lines-up")
    );
    assert_eq!(
        command_in(&linux, "ctrl-q", None, None).as_deref(),
        Some("application.quit")
    );

    let windows = spec.resolve(&knot_linux, Platform::Windows);
    assert_eq!(command_in(&windows, "ctrl-q", None, None), None);
    assert_eq!(
        command_in(&windows, "shift-alt-up", Some("editor"), None).as_deref(),
        Some("editor.copy-lines-up")
    );
}

#[test]
fn preset_spec_validates_base_null_commands_keys_and_required_fields() {
    let standalone: KeymapPresetSpec = serde_json::from_str(
        r#"{
            "name": "custom",
            "title": "Custom",
            "bindings": [{ "key": "secondary-r", "command": "custom.run" }]
        }"#,
    )
    .unwrap();
    assert_eq!(standalone.invalid_value(), None);
    let resolved = standalone.resolve(
        &[PresetBinding::new("cmd-s".into(), Some("file.save"), None)],
        Platform::MacOs,
    );
    assert_eq!(
        resolved.bindings,
        vec![PresetBinding::new("cmd-r".into(), Some("custom.run"), None)]
    );

    for (json, expected) in [
        (
            r#"{"name":"","title":"X","bindings":[]}"#,
            "name must be nonempty",
        ),
        (
            r#"{"name":"knot","title":"Knot","bindings":[]}"#,
            "knot keymap preset cannot be replaced",
        ),
        (
            r#"{"name":"x","title":"","bindings":[]}"#,
            "title must be nonempty",
        ),
        (
            r#"{"name":"x","title":"X","base":"vscode","bindings":[]}"#,
            "base must be \"knot\"",
        ),
        (
            r#"{"name":"x","title":"X","bindings":[{"key":"cmd-a","command":null}]}"#,
            "without base",
        ),
        (
            r#"{"name":"x","title":"X","base":"knot","bindings":[{"key":"secondary-","command":null}]}"#,
            "invalid key sequence",
        ),
        (
            r#"{"name":"x","title":"X","bindings":[{"key":"cmd-a","command":""}]}"#,
            "command name is empty",
        ),
        (
            r#"{"name":"x","title":"X","bindings":[{"key":"cmd-a","command":"run","context":"diff"}]}"#,
            "context requires a view",
        ),
        (
            r#"{"name":"x","title":"X","bindings":[{"key":"cmd-a","command":"run","view":"bad view"}]}"#,
            "view is invalid",
        ),
    ] {
        let spec: KeymapPresetSpec = serde_json::from_str(json).unwrap();
        let cause = spec.invalid_value().expect(json);
        assert!(cause.contains(expected), "{json}: {cause}");
    }

    // Missing `command` (as opposed to explicit `command: null`) and unknown fields fail deserialization.
    assert!(
        serde_json::from_str::<KeymapPresetSpec>(
            r#"{"name":"x","title":"X","base":"knot","bindings":[{"key":"cmd-a"}]}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<KeymapPresetSpec>(
            r#"{"name":"x","title":"X","bindings":[{"key":"cmd-a","command":{"name":"run","extra":1}}]}"#
        )
        .is_err()
    );

    let mut registry = PresetRegistry::new(
        vec![PresetBinding::new("cmd-s".into(), Some("file.save"), None)],
        Platform::MacOs,
    );
    let derived: KeymapPresetSpec = serde_json::from_str(
        r#"{
            "name": "derived",
            "title": "Derived",
            "base": "knot",
            "macos": [{ "key": "secondary-r", "command": "custom.run" }]
        }"#,
    )
    .unwrap();
    let owner = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
    registry.register_spec(owner, &derived);
    assert_eq!(registry.get("derived").unwrap().bindings.len(), 2);
    assert!(registry.select("derived".into(), false).is_some());
}
