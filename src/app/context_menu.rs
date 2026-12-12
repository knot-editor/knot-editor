//! The one native context menu: a gpui-component [`PopupMenu`] that takes
//! focus when it opens and reports when it closes.
//!
//! An owner keeps the open [`ContextMenu`], renders it with
//! [`ContextMenu::element`], and drops it from its `on_close` callback. The
//! window gives an open menu its own Knot-side focus layer (`Focus::Popup`),
//! so the keymap still matches first and a key it leaves goes to gpui's
//! dispatch, where the menu's own actions run.

use gpui::{
    Context, DismissEvent, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Point, SharedString, Styled as _, Subscription,
    Window, anchored, deferred, div, prelude::FluentBuilder as _, px,
};
use gpui_component::menu::{PopupMenu, PopupMenuItem};

use super::convert::ThemePaint as _;
use super::icons::{AppIcon, Spinner, icon_definition};
use super::keycaps::keycap_row;
use super::theme::{color, theme};
use crate::app::design_system;
use crate::app::zoom;

/// One row of a menu: an icon, a label, and the key caps of the command's
/// binding at the right edge.
pub(crate) struct MenuRow {
    /// Whether the menu draws an icon gutter. A menu without one skips it,
    /// whatever icons its commands have.
    pub icons: bool,
    pub icon: Option<String>,
    pub title: String,
    pub keys: Option<String>,
    pub disabled: bool,
    /// The icon is replaced by a spinner.
    pub busy: bool,
}

impl MenuRow {
    /// The row as a menu item that runs nothing yet. A disabled row is muted.
    /// Tests find its icon as `menu-icon-{title}` and its key caps as
    /// `menu-keycap-{title}-{n}`.
    pub(crate) fn item(self) -> PopupMenuItem {
        let Self {
            icons,
            icon: icon_name,
            title,
            keys,
            disabled,
            busy,
        } = self;
        let title = SharedString::from(title);
        PopupMenuItem::element(move |_, cx| {
            let icon = match &icon_name {
                _ if !icons => None,
                _ if busy => Some(Spinner.into_any_element()),
                Some(name) => Some(AppIcon::new(icon_definition(name, cx)).into_any_element()),
                None => Some(AppIcon::blank().into_any_element()),
            };
            let selector = title.to_string();
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(zoom::rems(design_system::space::MD))
                .w_full()
                .min_w(zoom::rems(design_system::popup::CONTEXT_MENU_MIN_WIDTH))
                .when(disabled, |row| {
                    row.text_color(theme(cx).paint_color(color::TEXT_MUTED))
                })
                .children(icon.map(|icon| {
                    div()
                        .debug_selector({
                            let selector = selector.clone();
                            move || format!("menu-icon-{selector}")
                        })
                        .child(icon)
                }))
                .child(div().flex_1().child(title.clone()))
                .children(
                    keys.as_deref()
                        .map(|keys| keycap_row(keys, Some(format!("menu-keycap-{selector}")), cx)),
                )
        })
        .disabled(disabled)
    }
}

/// An open context menu, which closes when dismissed or blurred.
pub(crate) struct ContextMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    _subscriptions: [Subscription; 2],
}

impl ContextMenu {
    /// Build a menu with `build`, show it at `position`, and give it focus.
    /// `action_context` is where its actions are dispatched. `on_close` runs
    /// when the menu is dismissed or loses focus.
    pub(crate) fn open<T: 'static>(
        window: &mut Window,
        cx: &mut Context<T>,
        position: Point<Pixels>,
        action_context: Option<FocusHandle>,
        build: impl FnOnce(PopupMenu) -> PopupMenu + 'static,
        on_close: fn(&mut T, &mut Context<T>),
    ) -> Self {
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            let menu = match action_context {
                Some(focus) => menu.action_context(focus),
                None => menu,
            };
            build(menu)
        });
        let menu_focus = menu.focus_handle(cx);
        let subscriptions = [
            cx.subscribe_in(&menu, window, move |this, _, _: &DismissEvent, _, cx| {
                on_close(this, cx)
            }),
            cx.on_blur(&menu_focus, window, move |this, _, cx| on_close(this, cx)),
        ];
        menu_focus.focus(window, cx);
        Self {
            menu,
            position,
            _subscriptions: subscriptions,
        }
    }

    /// The menu, anchored at its position above the other elements.
    pub(crate) fn element(&self) -> impl IntoElement + use<> {
        deferred(
            anchored()
                .position(self.position)
                .snap_to_window_with_margin(px(design_system::popup::WINDOW_MARGIN))
                .child(self.menu.clone()),
        )
        .with_priority(1)
    }
}
