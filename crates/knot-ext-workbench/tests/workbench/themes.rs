//! The bundled themes and the appearance switch.
use std::collections::BTreeSet;

use gpui::TestAppContext;

use super::bundled::{contributions, only};
use knot::test_support::TestProduct;
use knot_model::theme::{Appearance, native_color_definitions};

#[test]
fn the_bundled_themes_define_every_native_color_and_chrome_value() {
    let themes = contributions("@knot/themes").themes;
    let listed = themes
        .iter()
        .map(|theme| (theme.name.as_str(), theme.appearance))
        .collect::<Vec<_>>();
    use Appearance::{Dark, Light};
    assert_eq!(
        listed,
        [
            ("Knot Islands Dark", Dark),
            ("Knot Islands Light", Light),
            ("One Dark", Dark),
            ("One Light", Light),
            ("Catppuccin Mocha", Dark),
            ("Catppuccin Latte", Light),
            ("Tokyo Night", Dark),
            ("Tokyo Night Light", Light),
            ("Solarized Dark", Dark),
            ("Solarized Light", Light),
        ]
    );

    let colors = native_color_definitions()
        .into_iter()
        .map(|color| color.key)
        .collect::<BTreeSet<_>>();
    let chrome = BTreeSet::from([
        "accentWidth",
        "cardBorder",
        "cardGap",
        "cardInset",
        "cardRadius",
        "stripeWidth",
        "tabBarHeight",
        "tabInset",
        "tabRadius",
        "toolbarTint",
    ]);
    for theme in &themes {
        let name = &theme.name;
        let defined = theme.colors.keys().cloned().collect::<BTreeSet<_>>();
        assert_eq!(defined, colors, "{name}");
        let defined = theme
            .chrome
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        assert_eq!(defined, chrome, "{name}");
    }

    // Islands themes float rounded cards; flat themes meet at borders.
    let chrome = |name: &str, key: &str| {
        themes
            .iter()
            .find(|theme| theme.name == name)
            .unwrap()
            .chrome[key]
    };
    assert!(chrome("Knot Islands Dark", "cardRadius") > 0.);
    assert_eq!(chrome("Knot Islands Dark", "cardBorder"), 1.);
    assert_eq!(chrome("One Dark", "cardGap"), 0.);
    assert_eq!(chrome("One Dark", "cardBorder"), 1.);
}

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
