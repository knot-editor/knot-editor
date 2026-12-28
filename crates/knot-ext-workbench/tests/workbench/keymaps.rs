//! The bundled keymap presets, selected through the setting.
use gpui::TestAppContext;

use super::bundled::{contributions, only};
use knot::test_support::{TestProduct, wait_until};
use knot_model::commands::keymaps::{Platform, PresetBinding};

const PLATFORMS: [Platform; 3] = [Platform::MacOs, Platform::Windows, Platform::Linux];
const PC: [Platform; 2] = [Platform::Windows, Platform::Linux];

/// The bundled preset `name` resolved for `platform` over the `base` bindings.
fn preset(name: &str, base: &[PresetBinding], platform: Platform) -> Vec<PresetBinding> {
    contributions("@knot/keymaps")
        .keymap_presets
        .iter()
        .find(|preset| preset.name == name)
        .unwrap()
        .resolve(base, platform)
        .bindings
}

fn bind(key: &str, command: &str, view: Option<&str>) -> PresetBinding {
    PresetBinding::new(key.into(), Some(command), view)
}

/// The command `key` runs in `view`, outside any key context.
fn command<'a>(bindings: &'a [PresetBinding], key: &str, view: Option<&str>) -> Option<&'a str> {
    let mut found = bindings.iter().filter(|binding| {
        binding.key == key && binding.view.as_deref() == view && binding.context.is_none()
    });
    let command = found.next().and_then(|binding| binding.command.as_ref());
    assert!(found.next().is_none(), "{key} is bound more than once");
    command.map(|command| command.name.as_ref())
}

#[test]
fn vscode_unbinds_knot_only_keys_and_keeps_the_rest() {
    let base = [
        bind("cmd-d", "vcs.showChanges", Some("editor")),
        bind("cmd-1", "builtin.explorer.toggle", None),
        bind("cmd-e", "workspace.open-recent", None),
        bind("cmd-t", "workspace.search-everywhere", None),
        bind("cmd-t", "terminal.new", Some("terminal")),
        bind("cmd-k o", "workbench.close-other-tabs", None),
        bind("cmd-s", "file.save", None),
        bind("enter", "completion.accept", Some("editor")).in_context("completion"),
    ];
    let bindings = preset("vscode", &base, Platform::MacOs);
    assert_eq!(command(&bindings, "cmd-d", Some("editor")), None);
    assert_eq!(command(&bindings, "cmd-1", None), None);
    assert_eq!(command(&bindings, "cmd-e", None), None);
    assert_eq!(command(&bindings, "cmd-t", None), None);
    assert_eq!(
        command(&bindings, "cmd-t", Some("terminal")),
        Some("terminal.new")
    );
    assert_eq!(command(&bindings, "cmd-k o", None), None);
    assert_eq!(command(&bindings, "cmd-s", None), Some("file.save"));
    assert_eq!(
        command(&bindings, "cmd-alt-right", None),
        Some("workbench.next-tab")
    );
    assert!(bindings.contains(&base[7]));
}

#[test]
fn vscode_hunk_keys_replace_intellijs_in_editors_and_diffs() {
    let base = [
        bind("f7", "vcs.nextHunk", Some("editor")),
        bind("shift-f7", "vcs.previousHunk", Some("editor")),
        bind("f7", "diff.nextHunk", Some("editor")).in_context("diff"),
        bind("shift-f7", "diff.previousHunk", Some("editor")).in_context("diff"),
    ];
    for platform in PLATFORMS {
        let bindings = preset("vscode", &base, platform);
        let hunks = bindings
            .iter()
            .filter(|binding| binding.key.ends_with("f5") || binding.key.ends_with("f7"))
            .map(|binding| {
                let command = binding.command.as_ref().unwrap().name.as_ref();
                (binding.key.as_str(), command, binding.context.as_deref())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            hunks,
            [
                ("alt-f5", "vcs.nextHunk", None),
                ("shift-alt-f5", "vcs.previousHunk", None),
                ("alt-f5", "diff.nextHunk", Some("diff")),
                ("shift-alt-f5", "diff.previousHunk", Some("diff")),
            ]
        );
    }
}

#[test]
fn vscode_binds_its_quick_open_indent_and_history_keys() {
    let base = [
        bind("ctrl-d", "vcs.showChanges", Some("editor")),
        bind("ctrl-1", "builtin.explorer.toggle", None),
        bind("ctrl-q", "application.quit", None),
        bind("ctrl-k o", "workbench.close-other-tabs", None),
        bind("cmd-[", "workbench.back", None),
        bind("ctrl-[", "workbench.back", None),
    ];
    for platform in PC {
        let bindings = preset("vscode", &base, platform);
        assert_eq!(
            command(&bindings, "ctrl-e", None),
            Some("workspace.go-to-file")
        );
        assert_eq!(command(&bindings, "ctrl-d", Some("editor")), None);
        assert_eq!(command(&bindings, "ctrl-1", None), None);
        assert_eq!(command(&bindings, "ctrl-k o", None), None);
        assert_eq!(command(&bindings, "alt-left", None), Some("workbench.back"));
        assert_eq!(
            command(&bindings, "alt-right", None),
            Some("workbench.forward")
        );
    }
    let windows = preset("vscode", &base, Platform::Windows);
    assert_eq!(command(&windows, "ctrl-q", None), None);
    let linux = preset("vscode", &base, Platform::Linux);
    assert_eq!(command(&linux, "ctrl-q", None), Some("application.quit"));

    for (platform, mod_key) in [
        (Platform::MacOs, "cmd"),
        (Platform::Windows, "ctrl"),
        (Platform::Linux, "ctrl"),
    ] {
        let bindings = preset("vscode", &base, platform);
        let (outdent, indent) = (format!("{mod_key}-["), format!("{mod_key}-]"));
        assert_eq!(command(&bindings, &outdent, None), None);
        assert_eq!(command(&bindings, &indent, None), None);
        assert_eq!(
            command(&bindings, &outdent, Some("editor")),
            Some("editor.outdent-lines")
        );
        assert_eq!(
            command(&bindings, &indent, Some("editor")),
            Some("editor.indent-lines")
        );
    }
    let mac = preset("vscode", &base, Platform::MacOs);
    assert_eq!(command(&mac, "ctrl--", None), Some("workbench.back"));
    assert_eq!(
        command(&mac, "ctrl-shift--", None),
        Some("workbench.forward")
    );
}

#[test]
fn vscode_moves_copies_and_expands_with_its_own_keys() {
    let base = [
        bind("alt-up", "editor.expand-selection", Some("editor")),
        bind("shift-alt-up", "editor.move-lines-up", Some("editor")),
        bind("ctrl-w", "editor.expand-selection", Some("editor")),
        bind("ctrl-w", "workbench.close-tab", None),
    ];
    let editor = Some("editor");
    let mac = preset("vscode", &base, Platform::MacOs);
    assert_eq!(
        command(&mac, "alt-up", editor),
        Some("editor.move-lines-up")
    );
    assert_eq!(
        command(&mac, "shift-alt-up", editor),
        Some("editor.copy-lines-up")
    );
    assert_eq!(
        command(&mac, "ctrl-shift-cmd-right", editor),
        Some("editor.expand-selection")
    );
    for platform in PC {
        let bindings = preset("vscode", &base, platform);
        assert_eq!(command(&bindings, "ctrl-w", editor), None);
        assert_eq!(
            command(&bindings, "ctrl-w", None),
            Some("workbench.close-tab")
        );
        assert_eq!(
            command(&bindings, "shift-alt-right", editor),
            Some("editor.expand-selection")
        );
    }
    let linux = preset("vscode", &base, Platform::Linux);
    assert_eq!(command(&linux, "shift-alt-up", editor), None);
    assert_eq!(
        command(&linux, "ctrl-shift-alt-up", editor),
        Some("editor.copy-lines-up")
    );
}

#[test]
fn intellij_follows_its_default_keymap_on_each_platform() {
    let base = [
        bind("cmd-d", "vcs.showChanges", Some("editor")),
        bind("ctrl-d", "vcs.showChanges", Some("editor")),
        bind("cmd-shift-o", "editor.go-to-symbol", Some("editor")),
        bind("cmd-p", "workspace.go-to-file", None),
        bind("cmd-=", "workbench.zoom-in", None),
        bind("ctrl-y", "editor.redo", None),
        bind("ctrl-1", "builtin.explorer.toggle", None),
        bind("alt-1", "workbench.go-to-tab-1", None),
        bind("cmd-s", "file.save", None),
        bind("cmd-[", "workbench.back", None),
        bind("ctrl-[", "workbench.back", None),
    ];
    let editor = Some("editor");
    for platform in PLATFORMS {
        let bindings = preset("intellij", &base, platform);
        assert_eq!(
            command(&bindings, "shift shift", None),
            Some("workspace.search-everywhere")
        );
    }

    let mac = preset("intellij", &base, Platform::MacOs);
    assert_eq!(
        command(&mac, "cmd-d", editor),
        Some("editor.copy-lines-down")
    );
    assert_eq!(
        command(&mac, "cmd-shift-o", None),
        Some("workspace.go-to-file")
    );
    assert_eq!(command(&mac, "cmd-shift-o", editor), None);
    assert_eq!(
        command(&mac, "cmd-alt-o", editor),
        Some("editor.go-to-symbol")
    );
    assert_eq!(
        command(&mac, "cmd-shift-d", editor),
        Some("vcs.showChanges")
    );
    assert_eq!(command(&mac, "cmd-p", None), None);
    assert_eq!(command(&mac, "cmd-=", None), None);
    assert_eq!(command(&mac, "cmd-=", editor), Some("editor.unfold"));
    assert_eq!(command(&mac, "cmd-s", None), Some("file.save"));
    assert_eq!(command(&mac, "cmd-[", None), Some("workbench.back"));
    assert_eq!(command(&mac, "cmd-alt-left", None), Some("workbench.back"));
    assert_eq!(
        command(&mac, "cmd-alt-right", None),
        Some("workbench.forward")
    );

    for platform in PC {
        let bindings = preset("intellij", &base, platform);
        assert_eq!(
            command(&bindings, "ctrl-d", editor),
            Some("editor.copy-lines-down")
        );
        assert_eq!(command(&bindings, "ctrl-y", None), None);
        assert_eq!(
            command(&bindings, "ctrl-y", editor),
            Some("editor.delete-lines")
        );
        assert_eq!(
            command(&bindings, "ctrl-shift-n", None),
            Some("workspace.go-to-file")
        );
        assert_eq!(command(&bindings, "ctrl-1", None), None);
        assert_eq!(
            command(&bindings, "alt-1", None),
            Some("builtin.explorer.toggle")
        );
        assert_eq!(
            command(&bindings, "alt-right", None),
            Some("workbench.next-tab")
        );
        assert_eq!(command(&bindings, "ctrl-[", None), Some("workbench.back"));
        assert_eq!(
            command(&bindings, "ctrl-alt-left", None),
            Some("workbench.back")
        );
        assert_eq!(
            command(&bindings, "ctrl-alt-right", None),
            Some("workbench.forward")
        );
    }
}

#[gpui::test]
fn selecting_the_vscode_preset_changes_the_keys_and_keeps_the_completion_keys(
    cx: &mut TestAppContext,
) {
    let product = TestProduct::start(only(&["@knot/keymaps"]), cx);
    let (show_diff, completion) = if cfg!(target_os = "macos") {
        ("cmd-d", "enter")
    } else {
        ("ctrl-d", "enter")
    };
    assert_eq!(
        product
            .key_command(show_diff, Some("editor"), cx)
            .as_deref(),
        Some("vcs.showChanges")
    );

    product.set_setting("keymap.preset", "vscode".into(), cx);
    assert_eq!(product.key_command(show_diff, Some("editor"), cx), None);
    // The plain Enter still inserts a newline, so the completion Enter stayed
    // scoped to its key context.
    assert_eq!(
        product
            .key_command(completion, Some("editor"), cx)
            .as_deref(),
        Some("editor.insert-newline")
    );
}

#[gpui::test]
fn a_stored_preset_choice_is_applied_when_the_package_starts(cx: &mut TestAppContext) {
    let product = TestProduct::launch_windowed(only(&["@knot/keymaps"]), cx);
    product.set_setting("keymap.preset", "knot".into(), cx);
    product.write_record(
        "@knot/keymaps",
        "selection",
        serde_json::json!({ "preset": "vscode" }),
    );
    product.stop_package("@knot/keymaps", cx);
    product.reload_packages(cx);
    wait_until(cx, |cx| {
        product.setting("keymap.preset", None, cx) == Some("vscode".into())
    });
}
