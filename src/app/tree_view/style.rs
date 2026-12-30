//! How a tree draws its rows: the theme keys and shapes of each row.

use super::super::design_system;
use super::super::theme::color;
use knot_protocol::{TreeDecorationColor, TreeGroupStyle, declarations::HostArguments};

/// How much room a tree's rows take.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, HostArguments)]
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
    /// How the label draws as a section title, for a group.
    pub section_title: Option<TreeGroupStyle>,
    /// The height of a row without detail text, in pixels.
    pub height: f32,
}

/// The look of an item row, or of a group header of `group` style, of a
/// tree of `density`, as selected and muted, in a tree that has focus or not.
pub(super) fn row(
    density: TreeDensity,
    group: Option<TreeGroupStyle>,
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
    // A group is a title over its rows, with room above it that sets it off
    // from the rows before.
    if let Some(style) = group {
        let (foreground, height) = match style {
            TreeGroupStyle::Caps => (
                Some(color::LIST_GROUP_FOREGROUND),
                design_system::list::GROUP_ROW_HEIGHT,
            ),
            TreeGroupStyle::Bold => (None, design_system::list::BOLD_GROUP_ROW_HEIGHT),
        };
        return RowLook {
            background: selected.then_some(selection),
            foreground: if selected {
                Some(color::LIST_SELECTED_FOREGROUND)
            } else {
                foreground
            },
            hover: None,
            section_title: Some(style),
            height,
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
        section_title: None,
        height: match density {
            TreeDensity::Standard => design_system::list::ROW_HEIGHT,
            TreeDensity::Comfortable => design_system::list::COMFORTABLE_ROW_HEIGHT,
        },
    }
}

/// The height of a row of `look` that is the tree's `index`th: a group
/// that opens the tree has less room above its title.
pub(super) fn row_height(look: &RowLook, index: usize) -> f32 {
    match look.section_title {
        Some(TreeGroupStyle::Caps) if index == 0 => design_system::list::GROUP_FIRST_ROW_HEIGHT,
        Some(TreeGroupStyle::Bold) if index == 0 => {
            design_system::list::BOLD_GROUP_FIRST_ROW_HEIGHT
        }
        _ => look.height,
    }
}

/// The room above a `header` item row that is the tree's `index`th, which
/// sets it off from the rows before.
pub(super) fn header_space_above(header: bool, group: bool, index: usize) -> f32 {
    if header && !group && index > 0 {
        design_system::list::HEADER_SPACE_ABOVE
    } else {
        0.
    }
}

/// The color key a row's label takes from its resource decoration's
/// `color`: none when the decoration colors only the badge, or on a selected
/// row, which keeps a foreground that reads on the selection.
pub(super) fn decorated_label_color(
    color: Option<&str>,
    paints: TreeDecorationColor,
    selected: bool,
) -> Option<&str> {
    color.filter(|_| paints == TreeDecorationColor::Label && !selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPS: TreeGroupStyle = TreeGroupStyle::Caps;
    const BOLD: TreeGroupStyle = TreeGroupStyle::Bold;

    #[test]
    fn rows_and_groups_take_their_look() {
        let item = row(TreeDensity::Standard, None, false, false, true);
        assert_eq!(item.background, None);
        assert_eq!(item.foreground, None);
        assert_eq!(item.hover, Some(color::LIST_HOVER_BACKGROUND));
        assert_eq!(item.section_title, None);

        let group = row(TreeDensity::Standard, Some(CAPS), false, false, true);
        assert_eq!(group.section_title, Some(CAPS));
        assert_eq!(group.background, None);
        assert_eq!(group.hover, None);
        assert_eq!(group.foreground, Some(color::LIST_GROUP_FOREGROUND));

        // A bold title keeps the tree's text color.
        let bold = row(TreeDensity::Standard, Some(BOLD), false, false, true);
        assert_eq!(bold.section_title, Some(BOLD));
        assert_eq!(bold.foreground, None);
        assert_eq!(
            row(TreeDensity::Standard, Some(BOLD), true, false, true).foreground,
            Some(color::LIST_SELECTED_FOREGROUND)
        );

        let selected = row(TreeDensity::Standard, None, true, true, true);
        assert_eq!(selected.background, Some(color::LIST_SELECTED_BACKGROUND));
        assert_eq!(selected.foreground, Some(color::LIST_SELECTED_FOREGROUND));
        assert_eq!(selected.hover, None);
        assert_eq!(
            row(TreeDensity::Standard, None, true, false, false).background,
            Some(color::LIST_SELECTED_INACTIVE_BACKGROUND)
        );

        assert_eq!(
            row(TreeDensity::Standard, None, false, true, true).foreground,
            Some(color::TEXT_MUTED)
        );
    }

    #[test]
    fn a_decoration_colors_the_label_unless_it_paints_only_the_badge() {
        let modified = Some("vcs.modified");
        assert_eq!(
            decorated_label_color(modified, TreeDecorationColor::Label, false),
            modified
        );
        assert_eq!(
            decorated_label_color(modified, TreeDecorationColor::Badge, false),
            None
        );
        assert_eq!(
            decorated_label_color(modified, TreeDecorationColor::Label, true),
            None
        );
    }

    #[test]
    fn only_a_group_after_other_rows_takes_full_room_above_its_title() {
        let group = row(TreeDensity::Comfortable, Some(CAPS), false, false, true);
        assert_eq!(
            row_height(&group, 0),
            design_system::list::GROUP_FIRST_ROW_HEIGHT
        );
        assert_eq!(row_height(&group, 3), design_system::list::GROUP_ROW_HEIGHT);
        let bold = row(TreeDensity::Standard, Some(BOLD), false, false, true);
        assert_eq!(
            row_height(&bold, 0),
            design_system::list::BOLD_GROUP_FIRST_ROW_HEIGHT
        );
        assert_eq!(
            row_height(&bold, 3),
            design_system::list::BOLD_GROUP_ROW_HEIGHT
        );
        assert_eq!(
            row_height(&row(TreeDensity::Standard, None, false, false, true), 0),
            design_system::list::ROW_HEIGHT
        );
        assert_eq!(
            row_height(&row(TreeDensity::Comfortable, None, false, false, true), 0),
            design_system::list::COMFORTABLE_ROW_HEIGHT
        );
    }

    #[test]
    fn a_header_after_other_rows_has_room_above_it() {
        assert_eq!(header_space_above(true, false, 0), 0.);
        assert_eq!(
            header_space_above(true, false, 2),
            design_system::list::HEADER_SPACE_ABOVE
        );
        assert_eq!(header_space_above(false, false, 2), 0.);
        assert_eq!(header_space_above(true, true, 2), 0.);
    }
}
