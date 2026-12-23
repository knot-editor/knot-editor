//! The design system of native views: every visual length, text size,
//! weight, and opacity they set.
//!
//! The scales ([`space`], [`text`], [`radius`], [`size`], [`opacity`]) are
//! the system; the component modules below them name what each piece uses,
//! mostly in terms of the scales, so the same piece looks the same wherever
//! it appears. Views use these in place of literals. Every length is in
//! pixels at 100% zoom; surfaces convert one with [`zoom::rems`] (style
//! lengths) or [`zoom::scaled`] (painted lengths), so the chrome zooms as
//! one. Colors come only from the theme's color keys, and the chrome's shape
//! from its [`Chrome`](crate::app::theme::Chrome).

use gpui::FontWeight;

/// The spacing scale, for margins, paddings, and gaps.
pub(crate) mod space {
    pub(crate) const XXS: f32 = 2.;
    pub(crate) const XS: f32 = 4.;
    pub(crate) const SM: f32 = 6.;
    pub(crate) const MD: f32 = 8.;
    pub(crate) const LG: f32 = 10.;
    pub(crate) const XL: f32 = 12.;
    pub(crate) const XXL: f32 = 16.;
    pub(crate) const XXXL: f32 = 20.;
}

/// The type scale: text sizes by role.
pub(crate) mod text {
    /// Badges inside a row.
    pub(crate) const MICRO: f32 = 10.;
    /// Section headers and key chips.
    pub(crate) const CAPTION: f32 = 11.;
    /// Secondary text: descriptions, status, hints, toolbar faces.
    pub(crate) const SMALL: f32 = 12.;
    /// Lists, trees, controls, and tabs.
    pub(crate) const BODY: f32 = 13.;
    /// The reference size: text inputs and prose.
    pub(crate) const UI: f32 = 14.;
    /// Glyph faces that stand for an icon.
    pub(crate) const LARGE: f32 = 16.;
    /// Dialog titles.
    pub(crate) const TITLE: f32 = 18.;
}

/// Font weights by role.
pub(crate) mod weight {
    use super::FontWeight;

    /// Buttons and tags.
    pub(crate) const CONTROL: FontWeight = FontWeight::MEDIUM;
    /// Badges, pills, and titles that lead a section.
    pub(crate) const EMPHASIS: FontWeight = FontWeight::SEMIBOLD;
    /// Bold text and headers.
    pub(crate) const STRONG: FontWeight = FontWeight::BOLD;
}

/// The corner radii.
pub(crate) mod radius {
    pub(crate) const SM: f32 = 4.;
    pub(crate) const MD: f32 = 6.;
    pub(crate) const LG: f32 = 10.;
}

/// Sizes shared by several pieces.
pub(crate) mod size {
    /// A line: borders, separators, and rules.
    pub(crate) const LINE: f32 = 1.;
    /// A button.
    pub(crate) const CONTROL_HEIGHT: f32 = 26.;
    /// An icon button, as in a toolbar.
    pub(crate) const ICON_BUTTON: f32 = 22.;
    /// An icon beside text.
    pub(crate) const ICON: f32 = 16.;
    /// A pill: a count or a status badge inside a row.
    pub(crate) const PILL_HEIGHT: f32 = 18.;
}

/// Opacities by role, for a piece or a tint of a theme color.
pub(crate) mod opacity {
    /// A control that cannot be used now.
    pub(crate) const DISABLED: f32 = 0.4;
    /// A control whose operation runs.
    pub(crate) const BUSY: f32 = 0.7;
    /// A row that does not take part, such as an ignored file.
    pub(crate) const MUTED: f32 = 0.5;
    /// The background of a pill or badge in its own color.
    pub(crate) const TINT: f32 = 0.18;
    /// A soft wash of a foreground color, for a hover.
    pub(crate) const WASH: f32 = 0.1;
    /// A faint line or hover in a foreground color.
    pub(crate) const FAINT: f32 = 0.25;
}

/// A bar of icon buttons: a tool window's toolbar, and icon buttons side by
/// side in a controls row.
pub(crate) mod toolbar {
    use super::{radius, size, space, text};

    pub(crate) const HEIGHT: f32 = 37.;
    /// The space between the bar's edges and its buttons.
    pub(crate) const EDGE_PADDING: f32 = space::SM;
    /// The space between buttons.
    pub(crate) const GAP: f32 = space::XXS;
    /// A button's height and least width.
    pub(crate) const BUTTON_SIZE: f32 = size::ICON_BUTTON;
    pub(crate) const BUTTON_PADDING: f32 = space::XXS;
    pub(crate) const BUTTON_RADIUS: f32 = radius::SM;
    pub(crate) const BUTTON_TEXT_SIZE: f32 = text::SMALL;
    /// A status badge among the buttons.
    pub(crate) const BADGE_HEIGHT: f32 = 20.;
    pub(crate) const BADGE_WIDTH: f32 = 76.;
    pub(crate) const BADGE_PADDING: f32 = space::MD;
    pub(crate) const BADGE_TEXT_SIZE: f32 = text::SMALL;
}

/// The strip that joins line ranges of two editors, in window pixels like
/// the strip's width: the buttons of the band under the pointer.
pub(crate) mod connector {
    use super::space;

    /// A button's side as drawn.
    pub(crate) const BUTTON_SIZE: f32 = 24.;
    /// The side of the area around a button that clicks it.
    pub(crate) const HIT_SIZE: f32 = 32.;
    /// The space between the strip's edges and its buttons, and between the
    /// two buttons, as drawn; their hit areas meet in the middle.
    pub(crate) const INSET: f32 = space::MD;
    /// Wide enough for a button at each edge.
    pub(crate) const WIDTH: f32 = 2. * BUTTON_SIZE + 3. * INSET;
    pub(crate) const ICON_SIZE: f32 = 16.;
    /// How far the pointer may move between pressing a button and releasing
    /// it for the press to still click.
    pub(crate) const CLICK_SLOP: f32 = 4.;
}

/// A pill: a short text in a theme color on a tint of it, such as a row's
/// badge or count.
pub(crate) mod pill {
    use super::{size, space, text, weight};
    use gpui::FontWeight;

    pub(crate) const HEIGHT: f32 = size::PILL_HEIGHT;
    /// The width of a picker row's badge, which also marks the slot rows
    /// without one keep empty, and the least width of a tree row's pill.
    pub(crate) const WIDTH: f32 = 28.;
    /// The widest a tree row's pill grows before it cuts its text off.
    pub(crate) const MAX_WIDTH: f32 = 180.;
    pub(crate) const PADDING_X: f32 = space::XS;
    pub(crate) const TEXT_SIZE: f32 = text::MICRO;
    pub(crate) const WEIGHT: FontWeight = weight::EMPHASIS;
    /// The space after a pill that leads its row.
    pub(crate) const LEADING_GAP: f32 = space::XS;
    /// The space around a pill that follows a row's label.
    pub(crate) const MARGIN: f32 = space::SM;
}

/// The graph down a tree's rows.
pub(crate) mod graph {
    pub(crate) const LANE_WIDTH: f32 = 12.;
    pub(crate) const LINE_WIDTH: f32 = 2.;
    pub(crate) const DOT_SIZE: f32 = 8.;
    /// How many lanes show; the rest are cut off.
    pub(crate) const MAX_LANES: usize = 16;
}

/// A text button in the accent color, such as a row's or a notice's
/// action, set in a row below its owner's text.
pub(crate) mod link_button {
    use super::{radius, space, weight};
    use gpui::FontWeight;

    pub(crate) const PADDING_X: f32 = space::MD;
    pub(crate) const PADDING_Y: f32 = space::XXS;
    pub(crate) const RADIUS: f32 = radius::SM;
    pub(crate) const WEIGHT: FontWeight = weight::CONTROL;
    /// The space between buttons in their row.
    pub(crate) const GAP: f32 = space::XS;
    /// The row pulls left by a button's padding, so the first label lines up
    /// with the text above.
    pub(crate) const ROW_INDENT: f32 = -PADDING_X;
}

/// A notice: a card in the window's corner.
pub(crate) mod notice {
    use super::{size, space, text};

    pub(crate) const PADDING: f32 = space::XL;
    /// The space between the icon and the body.
    pub(crate) const GAP: f32 = space::LG;
    /// The space between the title and the message.
    pub(crate) const BODY_GAP: f32 = space::XXS;
    /// The room after the body that keeps it clear of the close button.
    pub(crate) const CLOSE_ROOM: f32 = 14.;
    pub(crate) const CLOSE_SIZE: f32 = size::PILL_HEIGHT;
    pub(crate) const CLOSE_INSET: f32 = space::MD;
    /// The room above the actions row.
    pub(crate) const ACTIONS_SPACE_ABOVE: f32 = space::SM;
    /// The room above the icon, which centers it on the first line.
    pub(crate) const ICON_SPACE_ABOVE: f32 = size::LINE;
    pub(crate) const TEXT_SIZE: f32 = text::SMALL;
    pub(crate) const MESSAGE_TEXT_SIZE: f32 = text::SMALL + 0.5;
    /// The pill that opens the notice history.
    pub(crate) const MORE_PADDING_X: f32 = space::LG;
    pub(crate) const MORE_PADDING_Y: f32 = 3.;
}

/// A key cap: one key of a binding.
pub(crate) mod keycap {
    use super::{space, text};

    pub(crate) const PADDING_X: f32 = space::SM;
    pub(crate) const PADDING_Y: f32 = space::XXS;
    pub(crate) const TEXT_SIZE: f32 = text::CAPTION;
    /// The space between the caps of a binding.
    pub(crate) const GAP: f32 = space::XS;
}

/// The transient message over the bottom of an editor.
pub(crate) mod message {
    use super::space;

    /// The room between the message and the editor's edges.
    pub(crate) const MARGIN: f32 = space::XXL;
    pub(crate) const PADDING_X: f32 = space::XL;
    pub(crate) const PADDING_Y: f32 = space::XS;
}

/// Popups: menus, dropdowns, and the completion list.
pub(crate) mod popup {
    use super::space;

    /// The least room a popup keeps from the window's edges.
    pub(crate) const WINDOW_MARGIN: f32 = space::MD;
    pub(crate) const CONTEXT_MENU_MIN_WIDTH: f32 = 288.;
    pub(crate) const COMPLETION_WIDTH: f32 = 360.;
    /// The room the completion list keeps from its editor's right edge.
    pub(crate) const COMPLETION_MARGIN: f32 = space::XXXL;
    /// The height the completion list keeps clear below the caret's line
    /// before it moves up.
    pub(crate) const COMPLETION_ROOM_HEIGHT: f32 = 230.;
    /// The space between a dropdown and its button or parent row.
    pub(crate) const GAP: f32 = space::XXS;
}

/// A popup menu: a card of rows in groups.
pub(crate) mod menu {
    use super::{radius, size, space, text};

    pub(crate) const PADDING: f32 = space::XS;
    /// The space between rows.
    pub(crate) const GAP: f32 = space::XXS;
    pub(crate) const RADIUS: f32 = radius::MD;
    pub(crate) const MIN_WIDTH: f32 = 128.;
    pub(crate) const MAX_WIDTH: f32 = 500.;
    pub(crate) const TEXT_SIZE: f32 = text::UI;
    pub(crate) const ROW_HEIGHT: f32 = size::CONTROL_HEIGHT;
    pub(crate) const ROW_PADDING_X: f32 = space::MD;
    pub(crate) const ROW_RADIUS: f32 = radius::MD;
    /// The line between groups, inset like the rows.
    pub(crate) const SEPARATOR: f32 = 2.;
    pub(crate) const SEPARATOR_MARGIN_Y: f32 = space::XXS;
}

/// A text field among controls: a framed editor.
pub(crate) mod text_field {
    use super::{radius, space};

    pub(crate) const RADIUS: f32 = radius::MD;
    /// The room between the field's top border and its text.
    pub(crate) const PADDING_TOP: f32 = space::SM;
    /// The room around the field in its row.
    pub(crate) const MARGIN_X: f32 = space::XL;
    pub(crate) const MARGIN_TOP: f32 = space::XXS;
    pub(crate) const MARGIN_BOTTOM: f32 = space::MD;
}

/// A tooltip.
pub(crate) mod tooltip {
    use super::{radius, space, text};

    pub(crate) const TEXT_SIZE: f32 = text::SMALL;
    pub(crate) const PADDING_X: f32 = space::MD;
    pub(crate) const PADDING_Y: f32 = space::XXS;
    pub(crate) const RADIUS: f32 = radius::MD;
    /// The room between the pointer and the tooltip.
    pub(crate) const OFFSET: f32 = space::XL;
}

/// The tabs of a composite view.
pub(crate) mod tabs {
    use super::{size, space, text};

    pub(crate) const STRIP_HEIGHT: f32 = 34.;
    pub(crate) const PADDING_X: f32 = space::XL;
    pub(crate) const PADDING_Y: f32 = space::SM;
    pub(crate) const TEXT_SIZE: f32 = text::UI;
    /// The space between the title and the close button.
    pub(crate) const GAP: f32 = space::MD;
    pub(crate) const CLOSE_SIZE: f32 = size::ICON;
}

/// A row of controls: labels, checkboxes, and buttons.
pub(crate) mod controls {
    use super::{radius, size, space, text, weight};
    use gpui::FontWeight;

    pub(crate) const TEXT_SIZE: f32 = text::BODY;
    /// The space between the row's edges and its controls; icon buttons at
    /// the end keep a toolbar's edge padding.
    pub(crate) const EDGE_PADDING: f32 = space::XL;
    pub(crate) const GAP: f32 = space::XL;
    /// The room above and below a row that is not a header.
    pub(crate) const PADDING_TOP: f32 = space::XXS;
    pub(crate) const PADDING_BOTTOM: f32 = space::LG;
    /// The height of a header row: labels and icon buttons.
    pub(crate) const HEADER_HEIGHT: f32 = 30.;
    /// The space between a control and its spinner.
    pub(crate) const SPINNER_GAP: f32 = space::XS;
    /// The primary button.
    pub(crate) const BUTTON_HEIGHT: f32 = size::CONTROL_HEIGHT;
    pub(crate) const BUTTON_PADDING: f32 = space::XL;
    pub(crate) const BUTTON_GAP: f32 = space::SM;
    pub(crate) const BUTTON_RADIUS: f32 = radius::MD;
    pub(crate) const BUTTON_WEIGHT: FontWeight = weight::CONTROL;
}

/// The ring around a control that has keyboard focus, drawn outside its
/// bounds in the focused text field's border color.
pub(crate) mod focus_ring {
    use super::{radius, space};

    pub(crate) const WIDTH: f32 = 2.;
    /// How far outside the control the ring's outer edge lies.
    pub(crate) const OFFSET: f32 = space::XS;
    pub(crate) const RADIUS: f32 = radius::MD;
}

/// A checkbox: its box, the check mark inside, and the label beside it.
pub(crate) mod checkbox {
    use super::{radius, space};

    pub(crate) const BOX_SIZE: f32 = 14.;
    pub(crate) const MARK_SIZE: f32 = 10.;
    pub(crate) const RADIUS: f32 = radius::SM;
    /// The space between the box and the label.
    pub(crate) const GAP: f32 = space::XS;
}

/// A workbench tab, and a tool window's title in its place.
pub(crate) mod workbench_tab {
    use super::{size, space, text, weight};
    use gpui::FontWeight;

    pub(crate) const PADDING_LEFT: f32 = space::XL;
    /// Narrower than the left, as the close button has room of its own.
    pub(crate) const PADDING_RIGHT: f32 = space::LG;
    pub(crate) const TEXT_SIZE: f32 = text::BODY;
    /// The space between the icon, the title, and the close button.
    pub(crate) const GAP: f32 = space::MD;
    pub(crate) const CLOSE_SIZE: f32 = size::ICON;
    /// The dot that marks unsaved changes, in the close button's place.
    pub(crate) const DIRTY_DOT: f32 = 7.;
    /// The room before the first tab of a bar whose tabs are pills.
    pub(crate) const PILL_BAR_INSET: f32 = space::SM;
    pub(crate) const TOOL_TITLE_PADDING_X: f32 = space::LG;
    pub(crate) const TOOL_TITLE_WEIGHT: FontWeight = weight::STRONG;
}

/// Heights and widths of the workbench chrome.
pub(crate) mod chrome {
    pub(crate) const STATUS_BAR_HEIGHT: f32 = 24.;
    /// A status or toolbar item, centered in its bar.
    pub(crate) const STATUS_ITEM_HEIGHT: f32 = 20.;
    pub(crate) const STATUS_BADGE_HEIGHT: f32 = 20.;
    pub(crate) const STATUS_BADGE_WIDTH: f32 = 32.;
    pub(crate) const STATUS_BADGE_SIZE: f32 = 11.;
    pub(crate) const STATUS_TEXT_SIZE: f32 = 12.;
    /// The padding beside a status item's text.
    pub(crate) const STATUS_ITEM_PADDING_X: f32 = super::space::MD;
    pub(crate) const STATUS_BADGE_PADDING_X: f32 = super::space::XS;
    /// The glyph size of a minimize, maximize, or close button in the toolbar row.
    pub(crate) const WINDOW_CONTROL_GLYPH_SIZE: f32 = 10.;
    /// The room above and below a separator between stripe groups.
    pub(crate) const STRIPE_SEPARATOR_MARGIN: f32 = super::space::SM;
    pub(crate) const STRIPE_BUTTON: f32 = 30.;
    pub(crate) const STRIPE_GROUP_MIN_HEIGHT: f32 = 60.;
    /// The unread dot on a stripe button and its inset from the button corner.
    pub(crate) const STRIPE_BADGE: f32 = 8.;
    pub(crate) const STRIPE_BADGE_INSET: f32 = 3.;
    /// The narrowest grab area of a dock or split resize handle.
    pub(crate) const MIN_RESIZE_HANDLE: f32 = 6.;
    /// The toolbar row's height; unscaled on macOS, where it matches the native window buttons.
    /// The width the native window buttons take at the toolbar row's start.
    pub(crate) const WINDOW_BUTTONS_WIDTH: f32 = 80.;
    pub(crate) const TOOLBAR_HEIGHT: f32 = 40.;
    /// The width of a minimize, maximize, or close button in the toolbar row.
    pub(crate) const WINDOW_CONTROL_WIDTH: f32 = 46.;
    /// The space between a text surface's left edge and its text, where no gutter sits.
    pub(crate) const TEXT_INSET: f32 = 4.;
    /// The space between a framed editor's border and its text.
    pub(crate) const FRAMED_TEXT_INSET: f32 = 8.;
    /// The text size of a framed editor, a text field among controls.
    pub(crate) const FRAMED_TEXT_SIZE: f32 = 13.;
    /// The width of a text field in an editor bar.
    pub(crate) const BAR_FIELD_WIDTH: f32 = 240.;
    /// The room below the breadcrumbs.
    pub(crate) const BREADCRUMBS_SPACE_BELOW: f32 = 3.;
}

/// Lists, trees, and pickers.
pub(crate) mod list {
    /// A row of a transient list.
    pub(crate) const ROW_HEIGHT: f32 = 24.;
    /// The gap between a picker panel's edge and its rows, and above and below them.
    pub(crate) const PICKER_INSET: f32 = 6.;
    /// The inset of a compact list's rows.
    pub(crate) const COMPACT_INSET: f32 = 4.;
    /// The picker query field's text size.
    pub(crate) const PICKER_INPUT_SIZE: f32 = 14.;
    /// The room above a picker section header that follows rows, outside
    /// its rule, and inside it.
    pub(crate) const PICKER_HEADER_SPACE_ABOVE: f32 = super::space::XL;
    pub(crate) const PICKER_HEADER_RULE_SPACE: f32 = super::space::MD;
    /// The room above the first section header, and below every one.
    pub(crate) const PICKER_HEADER_PADDING: f32 = super::space::XS;
    /// The text size of a picker section header.
    pub(crate) const PICKER_HEADER_SIZE: f32 = super::text::CAPTION;
    /// The text size of tree and picker rows.
    pub(crate) const TEXT_SIZE: f32 = 13.;
    /// The text size of a tree row's muted description beside its label.
    pub(crate) const DESCRIPTION_TEXT_SIZE: f32 = 12.;
    /// The width a row with cells keeps for the rest of its content before
    /// its cells start to shrink.
    pub(crate) const CELLS_CONTENT_WIDTH: f32 = 240.;
    /// The space before each cell of a tree row.
    pub(crate) const CELL_GAP: f32 = super::space::MD;
    /// The least height of a tree row with detail text.
    pub(crate) const TWO_LINE_ROW_HEIGHT: f32 = 44.;
    /// The line a tree row's label, icon, and trailing parts share when the
    /// row has detail text below.
    pub(crate) const FIRST_LINE_HEIGHT: f32 = 20.;
    /// The size of the icon of a row with detail text.
    pub(crate) const DETAIL_ICON_SIZE: f32 = 16.;
    /// The room above a row's detail text.
    pub(crate) const DETAIL_SPACE_ABOVE: f32 = super::space::XXS;
    /// The room above the action buttons under a row.
    pub(crate) const ACTIONS_SPACE_ABOVE: f32 = super::space::XS;
    /// The padding beside a bold group title's count.
    pub(crate) const COUNT_PADDING_X: f32 = 7.;
    /// The widest a row's detail text runs, to keep lines readable in a wide view.
    pub(crate) const DETAIL_MAX_WIDTH: f32 = 560.;
    /// A row of a comfortable tree.
    pub(crate) const COMFORTABLE_ROW_HEIGHT: f32 = 30.;
    /// The line of a tree group's title.
    pub(crate) const GROUP_TITLE_LINE_HEIGHT: f32 = 24.;
    /// The room above a tree group's title, which sets it off from the rows
    /// before.
    pub(crate) const GROUP_SPACE_ABOVE: f32 = 13.;
    /// The room above a tree group's title when it opens the tree.
    pub(crate) const GROUP_FIRST_SPACE_ABOVE: f32 = 2.;
    /// The room between a tree group's title and its first row.
    pub(crate) const GROUP_SPACE_BELOW: f32 = 2.;
    /// The room above and below the separator line over a tree group's title.
    pub(crate) const GROUP_SEPARATOR_MARGIN: f32 = 6.;
    /// A tree group's title row.
    pub(crate) const GROUP_ROW_HEIGHT: f32 =
        GROUP_SPACE_ABOVE + GROUP_TITLE_LINE_HEIGHT + GROUP_SPACE_BELOW;
    /// A tree group's title row when it opens the tree.
    pub(crate) const GROUP_FIRST_ROW_HEIGHT: f32 =
        GROUP_FIRST_SPACE_ABOVE + GROUP_TITLE_LINE_HEIGHT + GROUP_SPACE_BELOW;
    /// The room above a bold tree group's title.
    pub(crate) const BOLD_GROUP_SPACE_ABOVE: f32 = 6.;
    /// A bold tree group's title row.
    pub(crate) const BOLD_GROUP_ROW_HEIGHT: f32 = BOLD_GROUP_SPACE_ABOVE + GROUP_TITLE_LINE_HEIGHT;
    /// A bold tree group's title row when it opens the tree.
    pub(crate) const BOLD_GROUP_FIRST_ROW_HEIGHT: f32 =
        GROUP_FIRST_SPACE_ABOVE + GROUP_TITLE_LINE_HEIGHT;
    /// The line of the count pill of a bold tree group's title.
    pub(crate) const COUNT_LINE_HEIGHT: f32 = 18.;
    /// The room above a tree header row that follows other rows.
    pub(crate) const HEADER_SPACE_ABOVE: f32 = 14.;
    /// The text size of a tree group's title.
    pub(crate) const GROUP_TEXT_SIZE: f32 = super::text::CAPTION;
    /// The space between the letters of a tree group's title.
    pub(crate) const GROUP_LETTER_SPACING: f32 = 0.5;
    /// The gap between a list's edge and its rounded selection.
    pub(crate) const ROW_INSET: f32 = 4.;
    /// A tree row's content inset from the list's edge and the indent per depth level.
    pub(crate) const TREE_INSET: f32 = 10.;
    pub(crate) const TREE_INDENT: f32 = 12.;
    /// A tree row's badge dot.
    pub(crate) const BADGE_SIZE: f32 = 6.;
    /// A picker or transient panel.
    pub(crate) const PANEL_WIDTH: f32 = 560.;
    /// How far below the window top a picker panel starts.
    pub(crate) const PANEL_TOP: f32 = 80.;
}
