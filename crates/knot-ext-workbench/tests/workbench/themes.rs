//! The bundled themes and the appearance switch.
use gpui::TestAppContext;

use super::bundled::only;
use knot::test_support::TestProduct;

#[gpui::test]
fn the_bundled_themes_follow_an_appearance_switch(cx: &mut TestAppContext) {
    let product = TestProduct::start(only(&["@knot/themes"]), cx);
    product.apply_startup_theme(cx);
    assert!(product.theme_is_dark(cx));
    let dark_popover = product.theme_color("popover.background", cx);

    product.set_setting("theme.mode", "light".into(), cx);
    assert!(!product.theme_is_dark(cx));
    assert_ne!(product.theme_color("popover.background", cx), dark_popover);
}
