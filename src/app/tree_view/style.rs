//! How a tree draws its rows: the theme keys and shapes of each row for the
//! tree's style.

use super::super::theme::color;
use super::super::tokens;

/// How a tree draws its rows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum TreeStyle {
    /// Tool-window rows: banded group headers and a strong selection.
    #[default]
    Standard,
    /// A short list to pick from: section titles, key chips, a soft
    /// selection, and accented icons.
    Launcher,
}

/// The theme keys and shapes one row paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RowLook {
    pub background: Option<&'static str>,
    /// The text color; none keeps the tree's.
    pub foreground: Option<&'static str>,
    /// The background under the pointer; none for a row that shows no hover.
    pub hover: Option<&'static str>,
    /// The key icons that choose no color take; none for the default.
    pub icon: Option<&'static str>,
    /// Whether the label is a section title: uppercase and semibold.
    pub section_title: bool,
    /// Whether `statusText` shows as key chips.
    pub keycaps: bool,
    /// The corner radius of the row's fill, in pixels.
    pub radius: f32,
    /// The height of a row without detail text, in pixels.
    pub height: f32,
}

impl TreeStyle {
    /// The look of a group header or item row, as selected and muted.
    pub(super) fn row(self, group: bool, selected: bool, muted: bool) -> RowLook {
        // A group is a small title over its rows, with room above it that
        // sets it off from the rows before.
        if group {
            return RowLook {
                background: selected.then_some(color::LIST_SELECTED_BACKGROUND),
                foreground: Some(if selected {
                    color::LIST_SELECTED_FOREGROUND
                } else {
                    color::LIST_GROUP_FOREGROUND
                }),
                hover: None,
                icon: None,
                section_title: true,
                keycaps: false,
                radius: tokens::radius::SM,
                height: tokens::list::GROUP_ROW_HEIGHT,
            };
        }
        match self {
            Self::Standard => {
                let (background, foreground) = if selected {
                    (
                        Some(color::LIST_SELECTED_BACKGROUND),
                        Some(color::LIST_SELECTED_FOREGROUND),
                    )
                } else {
                    (None, muted.then_some(color::TEXT_MUTED))
                };
                RowLook {
                    background,
                    foreground,
                    hover: (!selected).then_some(color::LIST_HOVER_BACKGROUND),
                    icon: None,
                    section_title: false,
                    keycaps: false,
                    radius: tokens::radius::SM,
                    height: tokens::list::ROW_HEIGHT,
                }
            }
            Self::Launcher => RowLook {
                background: selected.then_some(color::LAUNCHER_SELECTED_BACKGROUND),
                foreground: (muted && !selected).then_some(color::TEXT_MUTED),
                hover: (!selected).then_some(color::LIST_HOVER_BACKGROUND),
                icon: Some(color::LAUNCHER_ICON),
                section_title: false,
                keycaps: true,
                radius: tokens::radius::MD,
                height: tokens::list::LAUNCHER_ROW_HEIGHT,
            },
        }
    }
}

/// The height of a row of `look` that is the tree's `index`th: a group
/// that opens the tree has no room above its title.
pub(super) fn row_height(look: &RowLook, index: usize) -> f32 {
    if look.section_title && index == 0 {
        tokens::list::GROUP_FIRST_ROW_HEIGHT
    } else {
        look.height
    }
}

/// The keys of a status text shown as chips, read as a key sequence the way
/// `display_key` formats one: each modifier symbol (`⇧⌘P`) or `+`-joined part
/// (`Ctrl+P`) of each space-separated keystroke.
pub(super) fn keycaps(text: &str) -> Vec<&str> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_rows_keep_the_tool_window_look() {
        let item = TreeStyle::Standard.row(false, false, false);
        assert_eq!(item.background, None);
        assert_eq!(item.foreground, None);
        assert_eq!(item.hover, Some(color::LIST_HOVER_BACKGROUND));
        assert!(!item.keycaps && !item.section_title && item.icon.is_none());
        assert_eq!(item.height, tokens::list::ROW_HEIGHT);

        // A group is a title without a band in every style.
        for style in [TreeStyle::Standard, TreeStyle::Launcher] {
            let group = style.row(true, false, false);
            assert!(group.section_title);
            assert_eq!(group.background, None);
            assert_eq!(group.hover, None);
            assert_eq!(group.foreground, Some(color::LIST_GROUP_FOREGROUND));
            assert_eq!(group.height, tokens::list::GROUP_ROW_HEIGHT);
        }

        let selected = TreeStyle::Standard.row(false, true, true);
        assert_eq!(selected.background, Some(color::LIST_SELECTED_BACKGROUND));
        assert_eq!(selected.foreground, Some(color::LIST_SELECTED_FOREGROUND));
        assert_eq!(selected.hover, None);

        let muted = TreeStyle::Standard.row(false, false, true);
        assert_eq!(muted.foreground, Some(color::TEXT_MUTED));
    }

    #[test]
    fn launcher_rows_use_section_titles_chips_and_a_soft_selection() {
        let item = TreeStyle::Launcher.row(false, false, false);
        assert!(item.keycaps && !item.section_title);
        assert_eq!(item.icon, Some(color::LAUNCHER_ICON));
        assert_eq!(item.background, None);
        assert_eq!(item.radius, tokens::radius::MD);

        // The soft fill keeps the row's own text color.
        let selected = TreeStyle::Launcher.row(false, true, true);
        assert_eq!(
            selected.background,
            Some(color::LAUNCHER_SELECTED_BACKGROUND)
        );
        assert_eq!(selected.foreground, None);
        assert_eq!(selected.hover, None);
    }

    #[test]
    fn only_a_group_after_other_rows_takes_room_above_its_title() {
        let group = TreeStyle::Standard.row(true, false, false);
        assert_eq!(row_height(&group, 0), tokens::list::GROUP_FIRST_ROW_HEIGHT);
        assert_eq!(row_height(&group, 3), tokens::list::GROUP_ROW_HEIGHT);
        let item = TreeStyle::Standard.row(false, false, false);
        assert_eq!(row_height(&item, 0), tokens::list::ROW_HEIGHT);
    }

    #[test]
    fn keycaps_split_a_key_sequence_into_keys() {
        assert_eq!(keycaps("⇧⌘P"), vec!["⇧", "⌘", "P"]);
        assert_eq!(keycaps("⌘K →"), vec!["⌘", "K", "→"]);
        assert_eq!(keycaps("Ctrl+Shift+P"), vec!["Ctrl", "Shift", "P"]);
        assert_eq!(keycaps("⌘+"), vec!["⌘", "+"]);
        assert_eq!(keycaps("M"), vec!["M"]);
        assert_eq!(keycaps("  "), Vec::<&str>::new());
    }
}
