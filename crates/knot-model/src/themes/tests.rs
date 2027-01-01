use super::*;
use crate::theme::{Chrome, color};
use knot_protocol::ExtensionId;
use knot_protocol::ExtensionKey;
use knot_protocol::ExtensionLifecycleId;

fn owner(lifecycle: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(lifecycle))
}

fn definition(name: &str, appearance: Appearance, background: &str) -> ThemeDefinition {
    ThemeDefinition {
        name: name.into(),
        appearance,
        colors: BTreeMap::from([(color::BACKGROUND.into(), background.into())]),
        syntax: BTreeMap::from([(
            "keyword".into(),
            SyntaxStyle {
                color: Some("#ff0000".into()),
                font_weight: Some(FontWeight(700)),
                ..Default::default()
            },
        )]),
        chrome: BTreeMap::new(),
    }
}

/// What `check` finds wrong with an invalid theme.
fn problem(theme: &ThemeDefinition) -> String {
    match theme.check() {
        Err(DecodeError::Field(error)) => error.to_string(),
        other => panic!("expected a field error, got {other:?}"),
    }
}

fn dark(name: &str) -> Selection {
    Selection {
        name: name.into(),
        appearance: Appearance::Dark,
    }
}

#[test]
fn the_latest_registration_of_a_name_wins_and_removal_reveals_the_previous() {
    let mut registry = ThemeRegistry::default();
    registry.register(owner(1), definition("Night", Appearance::Dark, "#111111"));
    let later = registry.register(owner(2), definition("Night", Appearance::Dark, "#222222"));
    registry.register(owner(2), definition("Day", Appearance::Light, "#eeeeee"));
    assert_eq!(
        registry.get("Night").unwrap().colors[color::BACKGROUND],
        "#222222"
    );
    assert_eq!(
        registry.list(),
        [
            ThemeInfo {
                name: "Day".into(),
                appearance: Appearance::Light
            },
            ThemeInfo {
                name: "Night".into(),
                appearance: Appearance::Dark
            },
        ]
    );

    assert!(!registry.unregister(owner(1), later));
    assert!(registry.unregister(owner(2), later));
    assert_eq!(
        registry.get("Night").unwrap().colors[color::BACKGROUND],
        "#111111"
    );
    registry.remove_lifecycle(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    assert!(registry.get("Night").is_none());
    assert_eq!(registry.list().len(), 1);
}

#[test]
fn a_registered_theme_fills_missing_keys_from_defaults_of_its_appearance() {
    let mut registry = ThemeRegistry::default();
    registry.register(owner(1), definition("Day", Appearance::Light, "#fafafa"));
    let theme = registry.theme(&dark("Day"));
    let defaults = Theme::defaults(Appearance::Light, &native_color_definitions());
    assert_eq!(theme.appearance, Appearance::Light);
    assert_eq!(theme.color(color::BACKGROUND), Color::rgb(0xfafafa));
    // editor.background defaults to background, so it follows the theme.
    assert_eq!(theme.color(color::EDITOR_BACKGROUND), Color::rgb(0xfafafa));
    assert_eq!(theme.color(color::TEXT), defaults.color(color::TEXT));
    let keyword = theme.style(Highlight::named("keyword.return"));
    assert_eq!(keyword.color, Some(Color::rgb(0xff0000)));
    assert_eq!(keyword.font_weight, Some(700));
    assert!(
        theme
            .style(Highlight::named("markup.strong"))
            .font_weight
            .is_some()
    );
}

#[test]
fn an_unregistered_name_uses_the_defaults_of_the_selected_appearance() {
    let registry = ThemeRegistry::default();
    let theme = registry.theme(&Selection {
        name: "Missing".into(),
        appearance: Appearance::Light,
    });
    assert_eq!(theme.appearance, Appearance::Light);
}

#[test]
fn extension_color_definitions_resolve_and_leave_with_their_lifecycle() {
    let mut registry = ThemeRegistry::default();
    let added = |dark: &str| ColorDefinition {
        key: "diff.add".into(),
        description: "Added lines".into(),
        dark: color_default(dark).unwrap(),
        light: color_default("#00ff00").unwrap(),
    };
    registry.define_color(owner(1), added("success")).unwrap();
    assert_eq!(
        registry.define_color(owner(2), added("#000000")),
        Err(DuplicateColor)
    );
    let native = ColorDefinition {
        key: color::TEXT.into(),
        ..added("#000000")
    };
    assert_eq!(registry.define_color(owner(2), native), Err(DuplicateColor));

    let mut themed = definition("Night", Appearance::Dark, "#111111");
    themed
        .colors
        .insert(color::SUCCESS.into(), "#123456".into());
    registry.register(owner(2), themed);
    assert_eq!(
        registry.theme(&dark("Night")).color("diff.add"),
        Color::rgb(0x123456)
    );

    registry.remove_lifecycle(ExtensionKey::new(
        ExtensionId::new(1),
        ExtensionLifecycleId::new(1),
    ));
    let theme = registry.theme(&dark("Night"));
    assert_eq!(theme.color("diff.add"), theme.color(color::TEXT));
    registry.define_color(owner(3), added("#abcdef")).unwrap();
}

#[test]
fn validation_rejects_bad_colors_captures_and_weights_but_keeps_open_keys() {
    let mut theme = definition("Night", Appearance::Dark, "#111111");
    theme
        .colors
        .insert("some.extension.key".into(), "#22222280".into());
    theme.syntax.insert("markup".into(), SyntaxStyle::default());
    assert_eq!(theme.check(), Ok(()));
    assert_eq!(theme.unknown_capture(), None);

    let mut invalid = theme.clone();
    invalid.colors.insert("text".into(), "red".into());
    assert_eq!(
        problem(&invalid),
        "colors.text must be #rrggbb or #rrggbbaa"
    );
    let mut invalid = theme.clone();
    invalid.syntax.insert(
        "type".into(),
        SyntaxStyle {
            font_weight: Some(FontWeight(950)),
            ..Default::default()
        },
    );
    assert_eq!(
        problem(&invalid),
        "syntax.type.fontWeight must be an integer from 100 to 900"
    );
    let mut invalid = theme;
    invalid
        .syntax
        .insert("keywords".into(), SyntaxStyle::default());
    assert_eq!(invalid.unknown_capture(), Some("keywords"));
    assert_eq!(color_default(""), None);
    assert_eq!(color_default("#12"), None);
}

#[test]
fn a_theme_sets_chrome_values_and_the_rest_keep_the_islands_defaults() {
    let mut flat = definition("Flat", Appearance::Dark, "#101010");
    flat.chrome = BTreeMap::from([("cardRadius".into(), 0.), ("cardBorder".into(), 1.)]);
    assert_eq!(flat.check(), Ok(()));
    let theme = flat.theme(&native_color_definitions());
    assert_eq!(theme.chrome.card_radius, 0.);
    assert_eq!(theme.chrome.card_border, 1.);
    assert_eq!(theme.chrome.card_gap, Chrome::default().card_gap);
}

#[test]
fn chrome_values_must_be_known_and_within_their_range() {
    for (key, value, expected) in [
        ("cardRadius", 100., "chrome.cardRadius must be from 0 to 24"),
        ("cardRadius", -1., "chrome.cardRadius must be from 0 to 24"),
        (
            "cornerRadius",
            1.,
            "chrome.cornerRadius is not a known field",
        ),
    ] {
        let mut theme = definition("Bad", Appearance::Dark, "#101010");
        theme.chrome = BTreeMap::from([(key.into(), value)]);
        assert_eq!(problem(&theme), expected);
    }
}
