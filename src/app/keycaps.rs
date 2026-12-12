//! Key bindings drawn as key caps: one bordered chip per key, shared by the
//! tree rows and the context menus.

use gpui::{App, Div, InteractiveElement as _, ParentElement as _, Styled as _, div, relative};

use super::convert::ThemePaint as _;
use super::design_system;
use super::theme::{color, theme};

/// The keys of a key binding, read the way `display_key` formats one: each
/// modifier symbol (`⇧⌘P`) or `+`-joined part (`Ctrl+P`) of each
/// space-separated keystroke.
pub(crate) fn split_keys(text: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    for stroke in text.split_whitespace() {
        let mut rest = stroke;
        while let Some(symbol) = rest.chars().next().filter(|c| "⌃⌥⇧⌘".contains(*c)) {
            let (modifier, tail) = rest.split_at(symbol.len_utf8());
            keys.push(modifier);
            rest = tail;
        }
        if rest.len() > 1 && rest.contains('+') {
            keys.extend(rest.split('+').filter(|part| !part.is_empty()));
        } else if !rest.is_empty() {
            keys.push(rest);
        }
    }
    keys
}

/// One key of a binding, drawn as a key cap: a bordered chip whose bottom
/// edge is heavier.
fn keycap(key: &str, cx: &App) -> Div {
    let theme = theme(cx);
    div()
        .px(super::zoom::rems(design_system::keycap::PADDING_X))
        .py(super::zoom::rems(design_system::keycap::PADDING_Y))
        .border_1()
        .border_b_2()
        .rounded(super::zoom::rems(design_system::radius::SM))
        .border_color(theme.paint_color(color::KEYCAP_BORDER))
        .bg(theme.paint_color(color::KEYCAP_BACKGROUND))
        .text_color(theme.paint_color(color::KEYCAP_FOREGROUND))
        .text_size(super::zoom::rems(design_system::keycap::TEXT_SIZE))
        .line_height(relative(1.))
        .child(key.to_owned())
}

/// The key caps of `binding` in a row. With a `selector`, cap `n` is
/// findable in tests as `{selector}-{n}`.
pub(crate) fn keycap_row(binding: &str, selector: Option<String>, cx: &App) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .gap(super::zoom::rems(design_system::keycap::GAP))
        .children(
            split_keys(binding)
                .into_iter()
                .enumerate()
                .map(|(index, key)| {
                    let cap = keycap(key, cx);
                    match selector.clone() {
                        Some(selector) => cap.debug_selector(move || format!("{selector}-{index}")),
                        None => cap,
                    }
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycaps_split_a_key_sequence_into_keys() {
        assert_eq!(split_keys("⇧⌘P"), vec!["⇧", "⌘", "P"]);
        assert_eq!(split_keys("⌘K →"), vec!["⌘", "K", "→"]);
        assert_eq!(split_keys("Ctrl+Shift+P"), vec!["Ctrl", "Shift", "P"]);
        assert_eq!(split_keys("⌘+"), vec!["⌘", "+"]);
        assert_eq!(split_keys("M"), vec!["M"]);
        assert_eq!(split_keys("  "), Vec::<&str>::new());
    }
}
