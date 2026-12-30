//! Native Knot: About: a floating window with the application's icon, name,
//! version, and commit, whose text the mouse selects for Copy.

use super::floating::{FloatingSpec, FloatingWindow};
use super::*;
use crate::app::build_info;
use crate::app::view_controls::{ControlItem, LabelText, RowAlign};
use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec};

/// The window's width, in logical pixels.
const WIDTH: f32 = 280.;

/// The icon's size, in logical pixels.
const ICON_SIZE: f32 = 64.;

/// The open About window.
struct AboutWindow(WindowHandle<FloatingWindow>);

impl Global for AboutWindow {}

/// A centered row holding `item`.
fn row(item: ControlItem) -> MemberSpec {
    MemberSpec {
        key: None,
        size: LayoutSize::Auto,
        focused: false,
        title: None,
        close: None,
        limit: None,
        resize: None,
        content: ContentSpec::Controls {
            items: vec![item],
            align: RowAlign::Center,
            wrap: true,
        },
    }
}

fn label(text: String, size: Option<f32>, font_weight: Option<u16>) -> ControlItem {
    ControlItem::Label {
        text: LabelText::Plain(text),
        size,
        color: None,
        font_weight: font_weight.map(knot_protocol::contributions::FontWeight),
        font_style: None,
        underline: false,
        selectable: true,
    }
}

fn layout() -> GroupSpec {
    GroupSpec {
        arrangement: Arrangement::Column,
        max_width: None,
        continuous: false,
        dividers: false,
        tabs: Default::default(),
        members: vec![
            row(ControlItem::Icon {
                icon: knot_model::icons::APP_ICON.into(),
                size: ICON_SIZE,
            }),
            row(label("Knot".to_owned(), Some(1.5), Some(600))),
            row(label(
                format!("Version {}", build_info::VERSION),
                None,
                None,
            )),
            row(label(format!("Commit {}", build_info::COMMIT), None, None)),
        ],
    }
}

/// Show the About window, focusing the one already open.
pub(super) fn show(cx: &mut App) {
    if let Some(open) = cx.try_global::<AboutWindow>().map(|about| about.0)
        && open
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let opening = floating::open(
        FloatingSpec {
            id: "about",
            layout: layout(),
            width: WIDTH,
            on_command: None,
            quit_on_close: false,
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let window = opening.await?;
        cx.update(|cx| cx.set_global(AboutWindow(window)));
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

/// The About window, while one is open.
#[cfg(test)]
pub(super) fn about_window(cx: &App) -> Option<WindowHandle<FloatingWindow>> {
    let AboutWindow(window) = cx.try_global::<AboutWindow>()?;
    cx.windows().contains(&(*window).into()).then_some(*window)
}
