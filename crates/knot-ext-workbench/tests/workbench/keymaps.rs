//! The bundled keymap presets, selected through the setting.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::{TestProduct, wait_until};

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
