//! The application theme: the installed global over the model's theme values.
use std::sync::LazyLock;

use gpui::{App, Global};

pub(crate) use knot_model::theme::*;

pub(super) struct ApplicationTheme(Theme);

impl Global for ApplicationTheme {}

/// The application theme: the installed global, else the dark defaults.
pub(crate) fn theme(cx: &App) -> &Theme {
    static DEFAULTS: LazyLock<Theme> = LazyLock::new(Theme::default);
    cx.try_global::<ApplicationTheme>()
        .map_or(&DEFAULTS, |theme| &theme.0)
}

/// The chrome's shape and weight: the theme's values, except where a
/// `chrome.*` setting overrides one.
pub(crate) fn chrome(cx: &App) -> Chrome {
    let mut chrome = theme(cx).chrome;
    for known in CHROME_KEYS {
        let setting = format!("{}{}", crate::app::settings::CHROME_PREFIX, known.key);
        if let Some(value) =
            crate::app::settings::chrome_value(&setting, cx).filter(|value| *value >= 0.)
        {
            chrome.set(known.key, value);
        }
    }
    chrome
}

/// The script that gives a web page the application theme.
pub(crate) fn web_script(cx: &App) -> String {
    knot_model::web::theme_script(theme(cx))
}

/// Replace the application theme and repaint every window.
pub(crate) fn set_theme(theme: Theme, cx: &mut App) {
    cx.set_global(ApplicationTheme(theme));
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::settle;

    /// Every surface takes its colors from the theme; tests, the color type, and
    /// its conversions may build colors.
    #[test]
    fn no_color_literals_outside_the_theme() {
        let mut offenders = Vec::new();
        let mut pending = vec![
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app")),
            std::path::PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/crates/knot-model/src"
            )),
        ];
        while let Some(path) = pending.pop() {
            if path.is_dir() {
                pending.extend(
                    std::fs::read_dir(&path)
                        .unwrap()
                        .map(|entry| entry.unwrap().path()),
                );
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !path.ends_with("theme.rs")
                && !path.ends_with("style.rs")
                && !path.ends_with("convert.rs")
                && !path.ends_with("tests.rs")
                && !path
                    .components()
                    .any(|component| component.as_os_str() == "tests")
            {
                let source = std::fs::read_to_string(&path).unwrap();
                for (index, line) in source.lines().enumerate() {
                    // `transparent_black()` paints nothing, so it is no color.
                    let line = line.replace("transparent_black()", "");
                    if ["rgb(0x", "rgba(0x", "hsla(", "white()", "black()"]
                        .iter()
                        .any(|literal| line.contains(literal))
                    {
                        offenders.push(format!("{}:{}", path.display(), index + 1));
                    }
                }
            }
        }
        assert!(offenders.is_empty(), "color literals: {offenders:#?}");
    }

    #[gpui::test]
    fn installing_a_theme_repaints_windows_and_replaces_the_defaults(
        cx: &mut gpui::TestAppContext,
    ) {
        struct Probe(std::rc::Rc<std::cell::Cell<usize>>);
        impl gpui::Render for Probe {
            fn render(
                &mut self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> impl gpui::IntoElement {
                self.0.set(self.0.get() + 1);
                gpui::Empty
            }
        }
        let renders = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.add_window({
            let renders = renders.clone();
            move |_, _| Probe(renders)
        });
        settle(cx);
        let before = renders.get();
        cx.update(|cx| {
            assert_eq!(theme(cx).appearance, Appearance::Dark);
            set_theme(
                Theme::defaults(Appearance::Light, &native_color_definitions()),
                cx,
            );
        });
        settle(cx);
        assert!(renders.get() > before);
        cx.update(|cx| assert_eq!(theme(cx).appearance, Appearance::Light));
    }
}
