//! Controls through which tests drive and observe a popup menu.

use super::*;

impl PopupMenu {
    /// The menu's rows as `title` or, when disabled, `(title)`, with `-` for a
    /// separator.
    pub(crate) fn rows_for_test(&self, cx: &App) -> Vec<String> {
        self.menu
            .read(cx)
            .items
            .iter()
            .map(|item| match item {
                Item::Row(entry) if entry.row.disabled => format!("({})", entry.row.title),
                Item::Row(entry) => entry.row.title.clone(),
                Item::Separator => "-".to_owned(),
            })
            .collect()
    }

    /// What runs the row titled `title`, as a click on it would.
    pub(crate) fn chooser_for_test(&self, title: &str) -> impl FnOnce(&mut App) + use<> {
        let (menu, title) = (self.menu.clone(), title.to_owned());
        move |cx| {
            menu.update(cx, |menu, cx| {
                let index = menu
                    .items
                    .iter()
                    .position(|item| matches!(item, Item::Row(entry) if entry.row.title == title))
                    .unwrap_or_else(|| panic!("the menu has no {title}"));
                menu.activate(index, cx);
            })
        }
    }
}
