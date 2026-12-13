//! The bundled keymap presets, selected through the setting.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::TestProduct;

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
