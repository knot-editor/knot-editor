//! The native popup menu: groups of [`MenuRow`]s, separated by a line, that
//! take focus when they open and report when they close.
//!
//! An owner keeps the open [`PopupMenu`], renders it with
//! [`PopupMenu::element`], and drops it from its `on_close` callback. The
//! window gives an open menu its own Knot-side focus layer (`Focus::Popup`):
//! the keymap matches first, and the window hands a key it leaves to the
//! menu with [`PopupMenu::key_down`]. Up and Down move the selection over
//! the enabled rows, Enter runs the selected row, and Escape, a click
//! outside, or a loss of focus closes the menu.

use crate::app::prepaint::PrepaintExt as _;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, DismissEvent, Div, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, anchored, deferred, div,
    prelude::FluentBuilder as _, px,
};

use super::convert::ThemePaint as _;
use super::icons::{AppIcon, Spinner, icon_definition};
use super::keycaps::keycap_row;
use super::theme::{color, theme};
use crate::app::design_system::{self, menu as tokens};
use crate::app::keys::Keystroke;
use crate::app::zoom;

/// One row of a menu: an icon, a label, and the key caps of the command's
/// binding at the right edge.
#[derive(Clone)]
pub(crate) struct MenuRow {
    /// Whether the menu draws an icon gutter. A menu without one skips it,
    /// whatever icons its commands have.
    pub icons: bool,
    /// Whether the menu draws a checkmark gutter, which it reserves when any
    /// of its rows can be checked.
    pub checks: bool,
    /// The row is drawn with a checkmark.
    pub checked: bool,
    pub icon: Option<String>,
    pub title: String,
    pub keys: Option<String>,
    pub disabled: bool,
    /// The icon is replaced by a spinner.
    pub busy: bool,
}

impl MenuRow {
    /// The row's content. A disabled row is muted. Tests find its icon as
    /// `menu-icon-{title}` and its key caps as `menu-keycap-{title}-{n}`.
    pub(crate) fn content(&self, cx: &App) -> Div {
        let icon = match &self.icon {
            _ if !self.icons => None,
            _ if self.busy => Some(Spinner.into_any_element()),
            Some(name) => Some(AppIcon::new(icon_definition(name, cx)).into_any_element()),
            None => Some(AppIcon::blank().into_any_element()),
        };
        let check = self.checks.then(|| {
            if self.checked {
                AppIcon::new(icon_definition("menu.check", cx)).into_any_element()
            } else {
                AppIcon::blank().into_any_element()
            }
        });
        let checked = self.checked;
        let selector = self.title.clone();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(zoom::rems(design_system::space::MD))
            .w_full()
            .min_w(zoom::rems(design_system::popup::CONTEXT_MENU_MIN_WIDTH))
            .when(self.disabled, |row| {
                row.text_color(theme(cx).paint_color(color::TEXT_MUTED))
            })
            .children(check.map(|check| {
                div()
                    .debug_selector({
                        let selector = selector.clone();
                        move || {
                            if checked {
                                format!("menu-check-{selector}")
                            } else {
                                format!("menu-unchecked-{selector}")
                            }
                        }
                    })
                    .child(check)
            }))
            .children(icon.map(|icon| {
                div()
                    .debug_selector({
                        let selector = selector.clone();
                        move || format!("menu-icon-{selector}")
                    })
                    .child(icon)
            }))
            .child(div().flex_1().child(SharedString::from(self.title.clone())))
            .children(
                self.keys
                    .as_deref()
                    .map(|keys| keycap_row(keys, Some(format!("menu-keycap-{selector}")), cx)),
            )
    }
}

/// What a row runs when it is activated.
type MenuAction = Rc<dyn Fn(&mut App)>;

/// A row of a menu and what it runs.
pub(crate) struct MenuEntry {
    row: MenuRow,
    action: MenuAction,
}

impl MenuEntry {
    pub(crate) fn new(row: MenuRow, action: impl Fn(&mut App) + 'static) -> Self {
        Self {
            row,
            action: Rc::new(action),
        }
    }

    /// Whether the row reserves the checkmark gutter.
    pub(crate) fn checks(&self) -> bool {
        self.row.checks
    }
}

enum Item {
    Row(MenuEntry),
    Separator,
}

/// The menu's rows and selection.
pub(crate) struct Menu {
    items: Vec<Item>,
    selected: Option<usize>,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Menu {
    /// A menu of `groups`, with a separator between each two that have rows.
    fn new(groups: Vec<Vec<MenuEntry>>, cx: &mut Context<Self>) -> Self {
        let mut items = Vec::new();
        for group in groups.into_iter().filter(|group| !group.is_empty()) {
            if !items.is_empty() {
                items.push(Item::Separator);
            }
            items.extend(group.into_iter().map(Item::Row));
        }
        Self {
            items,
            selected: None,
            focus: cx.focus_handle(),
        }
    }

    /// Whether each item can be selected: an enabled row.
    fn enabled(&self) -> Vec<bool> {
        self.items
            .iter()
            .map(|item| matches!(item, Item::Row(entry) if !entry.row.disabled))
            .collect()
    }

    /// Take a key; false when the menu has no use for it.
    fn key_down(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if keystroke.modifiers.modified() {
            return false;
        }
        match keystroke.key.as_str() {
            "up" | "down" => {
                self.selected = step(&self.enabled(), self.selected, keystroke.key == "down");
                cx.notify();
            }
            "enter" => {
                if let Some(index) = self.selected {
                    self.activate(index, cx);
                }
            }
            "escape" => cx.emit(DismissEvent),
            _ => return false,
        }
        true
    }

    /// Close the menu and run the row at `index`, unless it is disabled.
    fn activate(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Item::Row(entry)) = self.items.get(index) else {
            return;
        };
        if entry.row.disabled {
            return;
        }
        let action = entry.action.clone();
        cx.emit(DismissEvent);
        cx.defer(move |cx| action(cx));
    }

    fn render_row(
        &self,
        index: usize,
        entry: &MenuEntry,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let disabled = entry.row.disabled;
        let title = entry.row.title.clone();
        div()
            .id(("menu-row", index))
            .debug_selector(move || format!("menu-row-{title}"))
            .flex()
            .items_center()
            .h(zoom::rems(tokens::ROW_HEIGHT))
            .px(zoom::rems(tokens::ROW_PADDING_X))
            .rounded(zoom::rems(tokens::ROW_RADIUS))
            .when(self.selected == Some(index), |row| {
                row.bg(theme(cx).paint_color(color::LIST_HOVER_BACKGROUND))
            })
            .when(!disabled, |row| {
                row.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        this.selected = Some(index);
                    } else if this.selected == Some(index) && !window.last_input_was_keyboard() {
                        this.selected = None;
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.activate(index, cx)))
            })
            .child(entry.row.content(cx))
    }
}

/// The enabled item after `from`, or before it unless `forward`, wrapping
/// around the ends; from nothing, the first or the last.
fn step(enabled: &[bool], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = enabled.len();
    let start = match from {
        Some(index) => index,
        None if forward => count.checked_sub(1)?,
        None => 0,
    };
    (1..=count)
        .map(|offset| {
            if forward {
                (start + offset) % count
            } else {
                (start + count - offset) % count
            }
        })
        .find(|index| enabled[*index])
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = theme(cx).paint_color(color::POPOVER_BORDER);
        let rows = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| match item {
                Item::Row(entry) => self.render_row(index, entry, cx).into_any_element(),
                Item::Separator => div()
                    .debug_selector(|| "menu-separator".to_owned())
                    .h(zoom::rems(tokens::SEPARATOR))
                    .my(zoom::rems(tokens::SEPARATOR_MARGIN_Y))
                    .bg(line)
                    .into_any_element(),
            })
            .collect::<Vec<_>>();
        let theme = theme(cx);
        div()
            .id("popup-menu")
            .debug_selector(|| "popup-menu".to_owned())
            .track_focus(&self.focus)
            .occlude()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .flex()
            .flex_col()
            .gap(zoom::rems(tokens::GAP))
            .p(zoom::rems(tokens::PADDING))
            .min_w(zoom::rems(tokens::MIN_WIDTH))
            .max_w(zoom::rems(tokens::MAX_WIDTH))
            .rounded(zoom::rems(tokens::RADIUS))
            .border(zoom::rems(design_system::size::LINE))
            .border_color(theme.paint_color(color::POPOVER_BORDER))
            .bg(theme.paint_color(color::POPOVER_BACKGROUND))
            .shadow_md()
            .text_size(zoom::rems(tokens::TEXT_SIZE))
            .text_color(theme.paint_color(color::TEXT))
            .children(rows)
    }
}

/// An open popup menu, which closes when dismissed or blurred.
pub(crate) struct PopupMenu {
    menu: Entity<Menu>,
    position: Point<Pixels>,
    _subscriptions: [Subscription; 2],
}

impl PopupMenu {
    /// The menu's rows as `title` or, when disabled, `(title)`, with `-` for a
    /// separator.
    #[cfg(any(test, feature = "test-support"))]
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
    #[cfg(any(test, feature = "test-support"))]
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

    /// Show a menu of `groups` at `position` and give it focus. `on_close`
    /// runs when the menu is dismissed, activated, or loses focus; the first
    /// two give focus to `return_focus` first.
    pub(crate) fn open<T: 'static>(
        window: &mut Window,
        cx: &mut Context<T>,
        position: Point<Pixels>,
        groups: Vec<Vec<MenuEntry>>,
        return_focus: Option<FocusHandle>,
        on_close: fn(&mut T, &mut Context<T>),
    ) -> Self {
        let menu = cx.new(|cx| Menu::new(groups, cx));
        let focus = menu.read(cx).focus.clone();
        let subscriptions = [
            cx.subscribe_in(
                &menu,
                window,
                move |this, _, _: &DismissEvent, window, cx| {
                    if let Some(focus) = &return_focus {
                        focus.focus(window, cx);
                    }
                    on_close(this, cx)
                },
            ),
            cx.on_blur(&focus, window, move |this, _, cx| on_close(this, cx)),
        ];
        focus.focus(window, cx);
        Self {
            menu,
            position,
            _subscriptions: subscriptions,
        }
    }

    /// Give the menu a key the keymap left; false when it has no use for it.
    pub(crate) fn key_down(&self, keystroke: &Keystroke, cx: &mut App) -> bool {
        self.menu
            .update(cx, |menu, cx| menu.key_down(keystroke, cx))
    }

    /// The menu, anchored at its position above the other elements.
    pub(crate) fn element(&self) -> impl IntoElement + use<> {
        deferred(
            anchored()
                .position(self.position)
                .snap_to_window_with_margin(px(design_system::popup::WINDOW_MARGIN))
                .child(
                    div()
                        .child(self.menu.clone())
                        .on_prepaint(crate::app::web_view::overlay),
                ),
        )
        .with_priority(1)
    }
}

#[cfg(test)]
mod tests;
