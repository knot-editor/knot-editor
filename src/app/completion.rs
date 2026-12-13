//! The native completion list, painted with picker rows. Sessions and
//! aggregation live in [`knot_model::completion`].

use crate::app::prepaint::PrepaintExt as _;
use gpui::{prelude::*, *};

use crate::app::convert::ThemePaint as _;
use crate::app::editor::Editor;
use crate::app::picker::{PickerEntry, PickerRowContent, picker_row, row_height};

use super::theme::{color, theme};
use crate::app::design_system;
use crate::app::zoom;

pub(crate) use knot_model::completion::*;

/// The completion list of `surface`, its top-left corner at `anchor`; a
/// click on a row accepts it in `editor`.
pub(crate) fn render_completion(
    surface: &CompletionSurface,
    anchor: Point<Pixels>,
    editor: Entity<Editor>,
    cx: &App,
) -> AnyElement {
    let theme = theme(cx);
    let selected = surface.selected_item();
    let height = row_height(false, crate::app::zoom::factor(cx));
    let snapshot = surface.snapshot();
    let rows = surface
        .visible_items()
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let entry = PickerEntry {
                label: item.label.clone(),
                icon: Some(item.kind.icon().into()),
                hint: item.detail.clone(),
                ..PickerEntry::default()
            };
            let id = item.id;
            let editor = editor.clone();
            picker_row(
                PickerRowContent {
                    entry: &entry,
                    label_matches: &item.label_matches,
                    description_matches: &[],
                    badge_slot: false,
                    badge_at_end: false,
                    compact: false,
                },
                index,
                Some(item.id) == selected,
                height,
                move |_, _, cx| {
                    editor.update(cx, |editor, cx| editor.accept_completion_item(id, cx))
                },
                cx,
            )
        });
    let pending = snapshot.pending_provider_count;
    let list = div()
        .debug_selector(|| "completion-list".into())
        .w(zoom::rems(design_system::popup::COMPLETION_WIDTH))
        .py(zoom::rems(design_system::space::XS))
        .overflow_hidden()
        .rounded(zoom::rems(design_system::radius::MD))
        .border_1()
        .border_color(theme.paint_color(color::POPOVER_BORDER))
        .bg(theme.paint_color(color::POPOVER_BACKGROUND))
        .text_size(zoom::rems(design_system::text::UI))
        // A click on the list must not reach the text under it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(rows)
        .children(snapshot.failures.iter().map(|failure| {
            div()
                .px(zoom::rems(design_system::space::XL))
                .py(zoom::rems(design_system::space::XS))
                .text_color(theme.paint_color(color::ERROR))
                .child(format!("{}: {}", failure.provider_label, failure.message))
        }))
        .when(pending > 0, |list| {
            list.child(
                div()
                    .px(zoom::rems(design_system::space::XL))
                    .py(zoom::rems(design_system::space::XS))
                    .text_size(zoom::rems(design_system::text::SMALL))
                    .text_color(theme.paint_color(color::TEXT_MUTED))
                    .child("Waiting for completions…"),
            )
        });
    // The list reports itself, border included, over web pages.
    div()
        .absolute()
        .left(anchor.x)
        .top(anchor.y)
        .on_prepaint(crate::app::web_view::overlay)
        .child(list)
        .into_any_element()
}
