//! A window's modal: a panel centered over a scrim that shows a title and a
//! toolbar over a layout of views and controls.
//!
//! A window holds at most one modal. While it is open the workbench behind it
//! takes neither pointer nor keys: the window's focus layer is
//! [`Focus::Modal`], and the workbench's focus lands there. Pickers, inputs,
//! the palette, and menus open above it and return focus to it.
#![cfg_attr(
    not(test),
    expect(dead_code, reason = "no native surface opens a modal")
)]

use super::*;
use crate::app::convert::ThemePaint as _;
use crate::app::layout_view::LayoutView;
use crate::app::prepaint::PrepaintExt as _;
use crate::app::theme::{color, theme};
use crate::app::view_layout::{GroupSpec, Sizing, ToolbarButton};
use crate::app::view_tree::{ViewFocusChanged, ViewTreeChanged};
use crate::app::{design_system, zoom};

/// What a modal shows.
pub(crate) struct ModalSpec {
    /// Names the modal in its key context, `modal:<id>`.
    pub id: String,
    pub title: String,
    pub toolbar: Vec<ToolbarButton>,
    /// Holds at least one view or row of controls.
    pub layout: GroupSpec,
    /// In logical pixels; without one the panel sizes to its content.
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Whether an Escape the keymap leaves closes it.
    pub dismissable: bool,
}

/// Why a modal did not open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ModalRejection {
    /// The window already shows one.
    Open,
    /// The layout holds no view or row of controls.
    Empty,
}

/// The modal a window shows.
pub(super) struct WindowModal {
    title: SharedString,
    width: Option<f32>,
    height: Option<f32>,
    dismissable: bool,
    view: Entity<LayoutView>,
    _subscriptions: [Subscription; 3],
}

/// The least space left between the panel and the window's edges, in logical
/// pixels.
const MARGIN: f32 = 32.;

impl KnotWindow {
    /// Show `spec` over the workbench and give it focus, unless a picker,
    /// input, the palette, or a menu has it; focus returns to the modal from
    /// them.
    pub(crate) fn open_modal(
        &mut self,
        spec: ModalSpec,
        cx: &mut Context<Self>,
    ) -> Result<(), ModalRejection> {
        if self.modal.is_some() {
            return Err(ModalRejection::Open);
        }
        if spec.layout.leaf_count() == 0 {
            return Err(ModalRejection::Empty);
        }
        let window = window_id(cx.entity_id());
        let view = cx.new(|cx| LayoutView::new(spec.id, window, Sizing::Natural, cx));
        view.update(cx, |view, cx| {
            view.update(Some(spec.layout), Some(spec.toolbar), cx)
        });
        self.modal = Some(WindowModal {
            title: spec.title.into(),
            width: spec.width,
            height: spec.height,
            dismissable: spec.dismissable,
            _subscriptions: [
                cx.observe(&view, |_, _, cx| cx.notify()),
                cx.subscribe(&view, |_, _, _: &ViewTreeChanged, cx| {
                    crate::app::extensions::host::application_changed(cx)
                }),
                cx.subscribe(&view, |_, _, _: &ViewFocusChanged, cx| {
                    crate::app::extensions::host::application_changed(cx)
                }),
            ],
            view,
        });
        if self.focus == Focus::Workbench {
            self.set_focus(Focus::Modal, cx);
        }
        crate::app::extensions::host::application_changed(cx);
        cx.notify();
        Ok(())
    }

    /// Close the modal, returning focus to the workbench when the modal had
    /// it; false when none is open.
    pub(crate) fn close_modal(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(modal) = self.modal.take() else {
            return false;
        };
        modal.view.update(cx, |view, cx| view.clear(cx));
        if self.focus == Focus::Modal {
            self.focus_active_surface(cx);
        }
        crate::app::extensions::host::application_changed(cx);
        cx.notify();
        true
    }

    /// Close the modal for an Escape the keymap left, unless it is not
    /// dismissable; false when nothing closed.
    pub(super) fn dismiss_modal(&mut self, cx: &mut Context<Self>) -> bool {
        self.focus == Focus::Modal
            && self.modal.as_ref().is_some_and(|modal| modal.dismissable)
            && self.close_modal(cx)
    }

    /// The layout view of the open modal.
    pub(crate) fn modal_view(&self) -> Option<&Entity<LayoutView>> {
        self.modal.as_ref().map(|modal| &modal.view)
    }

    /// The layer the workbench's focus lands on: the modal while one covers
    /// the workbench.
    pub(super) fn workbench_layer(&self) -> Focus {
        if self.modal.is_some() {
            Focus::Modal
        } else {
            Focus::Workbench
        }
    }

    /// The target of a command run in the modal, at its focused view.
    pub(super) fn modal_target(&self, cx: &Context<Self>) -> Option<ProductCommandTarget> {
        use crate::app::view_tree::ViewTree as _;
        let layout = self.modal_view()?;
        let view = layout.read(cx).target().command_view()?;
        Some(self.with_resource(
            ProductCommandTarget {
                window: cx.entity().downgrade(),
                workbench: self.workbench.downgrade(),
                tab: None,
                focused: true,
                view: match view {
                    crate::app::workbench::CommandView::Extension(extension) => {
                        Some(extension.instance_id(cx))
                    }
                    _ => None,
                },
                leaf: Some(layout.view_node(cx).focused_leaf().id),
                layout: Some(WindowLayout::Modal(layout.downgrade())),
                active_editor: None,
                resource: None,
            },
            cx,
        ))
    }

    /// The modal over a scrim that takes every click meant for the
    /// workbench.
    pub(super) fn render_modal(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let modal = self.modal.as_ref()?;
        let zoom = zoom::factor(cx);
        let viewport = window.viewport_size();
        let margin = MARGIN * zoom;
        let header = design_system::toolbar::HEIGHT * zoom;
        let width = (modal.width.unwrap_or(design_system::list::PANEL_WIDTH) * zoom)
            .min(f32::from(viewport.width) - 2. * margin);
        let max_height = (f32::from(viewport.height) - 2. * margin).max(0.);
        let unavailable = self.layout_unavailable(&modal.view, cx);
        let shown = self.shown_tools(cx);
        let toolbar = LayoutView::header_toolbar(&modal.view, &unavailable, &shown, cx);
        let theme = theme(cx);
        let mut panel = div()
            .id("modal")
            .debug_selector(|| "modal".to_owned())
            .w(px(width.max(0.)))
            .max_h(px(max_height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(zoom::rems(design_system::radius::MD))
            .border_1()
            .border_color(theme.paint_color(color::POPOVER_BORDER))
            .bg(theme.paint_color(color::POPOVER_BACKGROUND))
            .shadow_lg()
            .child(
                div()
                    .flex_none()
                    .h(px(header))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .pl(zoom::rems(design_system::space::XL))
                    .pr(zoom::rems(design_system::toolbar::EDGE_PADDING))
                    .text_size(zoom::rems(design_system::text::UI))
                    .text_color(theme.paint_color(color::TEXT))
                    .child(modal.title.clone())
                    .children(toolbar),
            )
            .child(
                // Without a height the panel takes its content's, and the
                // content scrolls once the window cannot fit it.
                div()
                    .id("modal-content")
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(modal.height.is_some(), |content| content.flex_1())
                    .child(modal.view.clone()),
            );
        if let Some(height) = modal.height {
            panel = panel.h(px((height * zoom).min(max_height)));
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.paint_color(color::SCRIM))
                .occlude()
                .on_prepaint(crate::app::web_view::overlay)
                .child(panel),
        )
    }
}
