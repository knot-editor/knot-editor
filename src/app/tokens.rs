//! The application's shared sizes for native surfaces.
//!
//! Every length is in pixels at 100% zoom; surfaces convert one with
//! [`zoom::rems`] (style lengths) or [`zoom::scaled`] (painted lengths), so
//! the chrome zooms as one. Colors come from the theme's color keys, and the
//! chrome's shape and weight from its [`Chrome`](crate::app::theme::Chrome).

/// The corner radii.
pub(crate) mod radius {
    pub(crate) const SM: f32 = 4.;
    pub(crate) const MD: f32 = 6.;
    pub(crate) const LG: f32 = 10.;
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
    pub(crate) const FRAMED_TEXT_SIZE: f32 = 12.;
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
    /// The text size of a picker section header.
    pub(crate) const PICKER_HEADER_SIZE: f32 = 11.;
    /// The text size of a picker row's badge.
    pub(crate) const PICKER_BADGE_SIZE: f32 = 10.;
    /// The width of a picker row's badge, which also marks the slot rows
    /// without one keep empty.
    pub(crate) const PICKER_BADGE_WIDTH: f32 = 28.;
    /// The text size of tree and picker rows.
    pub(crate) const TEXT_SIZE: f32 = 13.;
    /// The text size of a tree row's muted description beside its label.
    pub(crate) const DESCRIPTION_TEXT_SIZE: f32 = 12.;
    /// The least height of a tree row with detail text.
    pub(crate) const TWO_LINE_ROW_HEIGHT: f32 = 44.;
    /// The line a tree row's label, icon, and trailing parts share when the
    /// row has detail text below.
    pub(crate) const FIRST_LINE_HEIGHT: f32 = 20.;
    /// The size of the icon of a row with detail text.
    pub(crate) const DETAIL_ICON_SIZE: f32 = 16.;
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
    pub(crate) const GROUP_TEXT_SIZE: f32 = 11.;
    /// The space between the letters of a tree group's title.
    pub(crate) const GROUP_LETTER_SPACING: f32 = 0.5;
    /// The text size of a key chip.
    pub(crate) const KEYCAP_TEXT_SIZE: f32 = 11.;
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
