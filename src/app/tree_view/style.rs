//! How a tree draws its rows: the theme keys and shapes of each row.

use super::super::theme::color;
use super::super::tokens;

/// How much room a tree's rows take.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum TreeDensity {
    /// Tool-window rows.
    #[default]
    Standard,
    /// Taller rows, for a short list to pick from such as a start page.
    Comfortable,
}

/// The theme keys and shapes one row paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RowLook {
    pub background: Option<&'static str>,
    /// The text color; none keeps the tree's.
    pub foreground: Option<&'static str>,
    /// The background under the pointer; none for a row that shows no hover.
    pub hover: Option<&'static str>,
    /// Whether the label is a section title: uppercase and semibold.
    pub section_title: bool,
    /// The height of a row without detail text, in pixels.
    pub height: f32,
}

/// The look of a group header or item row of a tree of `density`, as
/// selected and muted, in a tree that has focus or not.
pub(super) fn row(
    density: TreeDensity,
    group: bool,
    selected: bool,
    muted: bool,
    focused: bool,
) -> RowLook {
    // A tree without focus shows its selection in gray, so the blue marks
    // where the keyboard is.
    let selection = if focused {
        color::LIST_SELECTED_BACKGROUND
    } else {
        color::LIST_SELECTED_INACTIVE_BACKGROUND
    };
    // A group is a small title over its rows, with room above it that sets
    // it off from the rows before.
    if group {
        return RowLook {
            background: selected.then_some(selection),
            foreground: Some(if selected {
                color::LIST_SELECTED_FOREGROUND
            } else {
                color::LIST_GROUP_FOREGROUND
            }),
            hover: None,
            section_title: true,
            height: tokens::list::GROUP_ROW_HEIGHT,
        };
    }
    let (background, foreground) = if selected {
        (Some(selection), Some(color::LIST_SELECTED_FOREGROUND))
    } else {
        (None, muted.then_some(color::TEXT_MUTED))
    };
    RowLook {
        background,
        foreground,
        hover: (!selected).then_some(color::LIST_HOVER_BACKGROUND),
        section_title: false,
        height: match density {
            TreeDensity::Standard => tokens::list::ROW_HEIGHT,
            TreeDensity::Comfortable => tokens::list::COMFORTABLE_ROW_HEIGHT,
        },
    }
}

/// The height of a row of `look` that is the tree's `index`th: a group
/// that opens the tree has less room above its title.
pub(super) fn row_height(look: &RowLook, index: usize) -> f32 {
    if look.section_title && index == 0 {
        tokens::list::GROUP_FIRST_ROW_HEIGHT
    } else {
        look.height
    }
}

/// The keys of a key binding, read the way `display_key` formats one: each
/// modifier symbol (`⇧⌘P`) or `+`-joined part (`Ctrl+P`) of each
/// space-separated keystroke.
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
    fn rows_and_groups_take_their_look() {
        let item = row(TreeDensity::Standard, false, false, false, true);
        assert_eq!(item.background, None);
        assert_eq!(item.foreground, None);
        assert_eq!(item.hover, Some(color::LIST_HOVER_BACKGROUND));
        assert!(!item.section_title);

        let group = row(TreeDensity::Standard, true, false, false, true);
        assert!(group.section_title);
        assert_eq!(group.background, None);
        assert_eq!(group.hover, None);
        assert_eq!(group.foreground, Some(color::LIST_GROUP_FOREGROUND));

        let selected = row(TreeDensity::Standard, false, true, true, true);
        assert_eq!(selected.background, Some(color::LIST_SELECTED_BACKGROUND));
        assert_eq!(selected.foreground, Some(color::LIST_SELECTED_FOREGROUND));
        assert_eq!(selected.hover, None);
        assert_eq!(
            row(TreeDensity::Standard, false, true, false, false).background,
            Some(color::LIST_SELECTED_INACTIVE_BACKGROUND)
        );

        assert_eq!(
            row(TreeDensity::Standard, false, false, true, true).foreground,
            Some(color::TEXT_MUTED)
        );
    }

    #[test]
    fn only_a_group_after_other_rows_takes_full_room_above_its_title() {
        let group = row(TreeDensity::Comfortable, true, false, false, true);
        assert_eq!(row_height(&group, 0), tokens::list::GROUP_FIRST_ROW_HEIGHT);
        assert_eq!(row_height(&group, 3), tokens::list::GROUP_ROW_HEIGHT);
        assert_eq!(
            row_height(&row(TreeDensity::Standard, false, false, false, true), 0),
            tokens::list::ROW_HEIGHT
        );
        assert_eq!(
            row_height(&row(TreeDensity::Comfortable, false, false, false, true), 0),
            tokens::list::COMFORTABLE_ROW_HEIGHT
        );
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
