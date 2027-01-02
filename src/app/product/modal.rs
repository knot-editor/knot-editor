//! A window's modal: a native dialog window that shows a title and a toolbar
//! over a layout of views and controls. It is a sheet on macOS, and a window
//! that its parent owns and that blocks it elsewhere.
//!
//! A window holds at most one modal, and opens one only while it is the
//! main window, where gpui attaches a dialog. The window keeps the modal's
//! layout, focus, and key routing: while it is open its focus layer is
//! [`Focus::Modal`], the workbench's focus lands there, and the dialog hands
//! its keys, menu commands, and clicks to the window.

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
    /// In logical pixels; without one the dialog sizes to its content.
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// Whether an Escape the keymap leaves closes it.
    pub dismissable: bool,
}

/// What `update_modal` replaces; a part left out stays.
pub(crate) struct ModalUpdate {
    pub title: Option<String>,
    pub toolbar: Option<Vec<ToolbarButton>>,
    pub layout: Option<GroupSpec>,
}

/// Why a modal closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ModalClose {
    /// An Escape the keymap left.
    Escape,
    /// Its window, or the dialog's own, closed.
    Window,
    /// `modal.close`, or the owner's `close`.
    Command,
}

impl ModalClose {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Escape => "escape",
            Self::Window => "window",
            Self::Command => "command",
        }
    }
}

/// Why a modal did not open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ModalRejection {
    /// The window already shows one.
    Open,
    /// The layout holds no view or row of controls.
    Empty,
    /// The window is not the main window, which gpui attaches a dialog to.
    NotMain,
    /// The window shows no modal.
    Closed,
}

/// The modal a window shows.
pub(super) struct WindowModal {
    id: String,
    title: SharedString,
    width: Option<f32>,
    height: Option<f32>,
    dismissable: bool,
    view: Entity<LayoutView>,
    /// The dialog showing it, once open; a window without a native window
    /// shows none.
    native: Option<AnyWindowHandle>,
    _subscriptions: [Subscription; 3],
}

/// The least space left between the dialog and the parent window's edges,
/// in logical pixels.
const MARGIN: f32 = 32.;

impl KnotWindow {
    /// Show `spec` in a dialog over the window and give it focus.
    pub(crate) fn open_modal(
        &mut self,
        spec: ModalSpec,
        cx: &mut Context<Self>,
    ) -> Result<Vec<crate::app::workbench::ExtensionView>, ModalRejection> {
        if self.modal.is_some() {
            return Err(ModalRejection::Open);
        }
        if spec.layout.leaf_count() == 0 {
            return Err(ModalRejection::Empty);
        }
        if active_window(cx).is_none_or(|window| window.entity_id() != cx.entity_id()) {
            return Err(ModalRejection::NotMain);
        }
        let window = window_id(cx.entity_id());
        let id = spec.id.clone();
        let view = cx.new(|cx| LayoutView::new(spec.id, window, Sizing::Natural, cx));
        let hosted = view
            .update(cx, |view, cx| {
                view.update(Some(spec.layout), Some(spec.toolbar), cx)
            })
            .map(|change| change.attached)
            .unwrap_or_default();
        self.modal = Some(WindowModal {
            id,
            title: spec.title.into(),
            width: spec.width,
            height: spec.height,
            dismissable: spec.dismissable,
            native: None,
            _subscriptions: [
                cx.observe(&view, |_, _, cx| cx.notify()),
                cx.subscribe(&view, |_, _, _: &ViewTreeChanged, cx| {
                    crate::app::extensions::host::application_changed(cx)
                }),
                cx.subscribe(&view, |_, _, _: &ViewFocusChanged, cx| {
                    crate::app::extensions::host::application_changed(cx)
                }),
            ],
            view: view.clone(),
        });
        if let Some(parent) = self.native_window {
            open_dialog(cx.weak_entity(), view, parent, cx);
        }
        self.set_focus(Focus::Modal, cx);
        crate::app::extensions::host::application_changed(cx);
        cx.notify();
        Ok(hosted)
    }

    /// Replace what the open modal shows, each part when given. Returns the
    /// views the new layout added, which the host binds; `None` when no
    /// modal is open.
    pub(crate) fn update_modal(
        &mut self,
        update: ModalUpdate,
        cx: &mut Context<Self>,
    ) -> Result<Vec<crate::app::workbench::ExtensionView>, ModalRejection> {
        if update
            .layout
            .as_ref()
            .is_some_and(|layout| layout.leaf_count() == 0)
        {
            return Err(ModalRejection::Empty);
        }
        let modal = self.modal.as_mut().ok_or(ModalRejection::Closed)?;
        if let Some(title) = update.title {
            modal.title = title.into();
        }
        let view = modal.view.clone();
        let hosted = view
            .update(cx, |view, cx| {
                view.update(update.layout, update.toolbar, cx)
            })
            .map(|change| change.attached)
            .unwrap_or_default();
        crate::app::extensions::host::application_changed(cx);
        cx.notify();
        Ok(hosted)
    }

    /// The open modal's title.
    pub(crate) fn modal_title(&self) -> Option<SharedString> {
        self.modal.as_ref().map(|modal| modal.title.clone())
    }

    /// Close the modal and its dialog, returning focus to the workbench;
    /// false when none is open.
    pub(crate) fn close_modal(&mut self, reason: ModalClose, cx: &mut Context<Self>) -> bool {
        let Some(modal) = self.take_modal(reason, cx) else {
            return false;
        };
        if let Some(dialog) = modal.native {
            let parent = self.native_window;
            // Deferred, since the dialog may be routing the key that closes it.
            cx.defer(move |cx| {
                let active = dialog
                    .update(cx, |_, window, _| {
                        let active = window.is_window_active();
                        window.remove_window();
                        active
                    })
                    .unwrap_or(false);
                // Removing a sheet leaves no window key, so the window takes
                // the keyboard back.
                if active && let Some(parent) = parent {
                    let _ = parent.update(cx, |_, window, _| window.activate_window());
                }
            });
        }
        true
    }

    /// Close the modal `dialog` shows, as its native window closes.
    fn dialog_closed(&mut self, dialog: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.modal.as_ref().and_then(|modal| modal.native) == Some(dialog) {
            self.take_modal(ModalClose::Window, cx);
        }
    }

    fn take_modal(&mut self, reason: ModalClose, cx: &mut Context<Self>) -> Option<WindowModal> {
        let modal = self.modal.take()?;
        crate::app::extensions::host::modal_closed(cx.entity_id(), modal.id.clone(), reason, cx);
        cx.global::<ApplicationWindows>()
            .set_modal_window(cx.entity_id(), None);
        modal.view.update(cx, |view, cx| view.clear(cx));
        if self.focus == Focus::Modal {
            self.focus_active_surface(cx);
        }
        crate::app::extensions::host::application_changed(cx);
        if modal.id == trust_prompt::MODAL_ID {
            self.trust_modal_closed(cx);
        }
        cx.notify();
        Some(modal)
    }

    /// Close the modal for an Escape the keymap left, unless it is not
    /// dismissable; false when nothing closed.
    pub(super) fn dismiss_modal(&mut self, cx: &mut Context<Self>) -> bool {
        self.focus == Focus::Modal
            && self.modal.as_ref().is_some_and(|modal| modal.dismissable)
            && self.close_modal(ModalClose::Escape, cx)
    }

    /// The layout view of the open modal.
    pub(crate) fn modal_view(&self) -> Option<&Entity<LayoutView>> {
        self.modal.as_ref().map(|modal| &modal.view)
    }

    /// The dialog window showing the open modal.
    pub(crate) fn modal_window(&self) -> Option<AnyWindowHandle> {
        self.modal.as_ref().and_then(|modal| modal.native)
    }

    /// The native window that takes the keyboard: the modal's dialog while
    /// one shows, else the window's own.
    pub(super) fn input_window(&self) -> Option<AnyWindowHandle> {
        self.modal_window().or(self.native_window)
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
        Some(self.with_resources(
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
                resources: Default::default(),
            },
            cx,
        ))
    }
}

/// Open the dialog showing `view`, the layout of `window`'s modal, over its
/// native window `parent`. A modal closed before the dialog opens closes it.
fn open_dialog(
    window: WeakEntity<KnotWindow>,
    view: Entity<LayoutView>,
    parent: AnyWindowHandle,
    cx: &mut Context<KnotWindow>,
) {
    let modal = window.clone();
    cx.defer(move |cx| {
        let Some((title, width, height)) = modal.upgrade().and_then(|modal| {
            let modal = modal.read(cx).modal.as_ref()?;
            (modal.view == view).then(|| (modal.title.clone(), modal.width, modal.height))
        }) else {
            return;
        };
        let Ok(parent_bounds) = parent.update(cx, |_, window, _| window.bounds()) else {
            return;
        };
        let zoom = zoom::factor(cx);
        let limit = size(
            (parent_bounds.size.width - px(2. * MARGIN * zoom)).max(px(0.)),
            (parent_bounds.size.height - px(2. * MARGIN * zoom)).max(px(0.)),
        );
        let first_width =
            px(width.unwrap_or(design_system::list::PANEL_WIDTH) * zoom).min(limit.width);
        // The height is a first guess that the content corrects once laid out.
        let first = size(first_width, px(design_system::toolbar::HEIGHT * zoom));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered_at(
                parent_bounds.center(),
                first,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.clone()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            kind: WindowKind::Dialog,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let parent_window = window.clone();
        let opening = cx.open_window(options, move |native_window, cx| {
            let dialog = native_window.window_handle();
            native_window.on_window_should_close(cx, {
                let window = parent_window.clone();
                move |_, cx| {
                    window
                        .update(cx, |window, cx| window.dialog_closed(dialog, cx))
                        .ok();
                    true
                }
            });
            cx.new(|cx: &mut Context<ModalWindow>| {
                let mut subscriptions = vec![
                    cx.observe(&view, |_, _, cx| cx.notify()),
                    cx.observe_window_activation(native_window, |this, window, cx| {
                        if window.is_window_active()
                            && let Some(parent) = this.parent.upgrade()
                        {
                            cx.global::<ApplicationWindows>()
                                .activate(parent.entity_id());
                            crate::app::notifications::withdraw_system(cx);
                            cx.defer(launch::refresh_menu_availability);
                        }
                    }),
                ];
                if let Some(parent) = parent_window.upgrade() {
                    // The dialog shows the window's dropdown and what its
                    // toolbar can run, and goes when the window does.
                    subscriptions.push(cx.observe(&parent, |_, _, cx| cx.notify()));
                    subscriptions.push(cx.observe_release(&parent, move |_, _, cx| {
                        cx.defer(move |cx| {
                            let _ = dialog.update(cx, |_, window, _| window.remove_window());
                        })
                    }));
                }
                ModalWindow {
                    parent: parent_window,
                    view,
                    title,
                    height,
                    width,
                    limit,
                    _subscriptions: subscriptions,
                }
            })
        });
        cx.spawn(async move |cx| {
            let Ok(dialog) = opening.await else {
                return;
            };
            let dialog = AnyWindowHandle::from(dialog);
            cx.update(|cx| {
                let shown = window.upgrade().is_some_and(|window| {
                    window.update(cx, |window, cx| window.dialog_opened(dialog, cx))
                });
                if !shown {
                    let _ = dialog.update(cx, |_, window, _| window.remove_window());
                }
            });
        })
        .detach();
    });
}

impl KnotWindow {
    /// Record `dialog` as the modal's, and focus it; false when the modal
    /// closed while it opened.
    fn dialog_opened(&mut self, dialog: AnyWindowHandle, cx: &mut Context<Self>) -> bool {
        let Some(modal) = self.modal.as_mut().filter(|modal| modal.native.is_none()) else {
            return false;
        };
        let shows = dialog
            .downcast::<ModalWindow>()
            .and_then(|handle| handle.read(cx).ok())
            .is_some_and(|shown| shown.view == modal.view);
        if !shows {
            return false;
        }
        modal.native = Some(dialog);
        cx.global::<ApplicationWindows>()
            .set_modal_window(cx.entity_id(), Some(dialog));
        self.follow_focus(cx);
        true
    }
}

/// The root of a modal's dialog window. It renders the modal's layout and
/// hands its keys, commands, and clicks to the window the modal belongs to.
pub(crate) struct ModalWindow {
    parent: WeakEntity<KnotWindow>,
    view: Entity<LayoutView>,
    title: SharedString,
    width: Option<f32>,
    height: Option<f32>,
    /// The most the dialog takes: the parent window's size, less a margin.
    limit: Size<Pixels>,
    _subscriptions: Vec<Subscription>,
}

impl ModalWindow {
    /// The window the modal belongs to.
    pub(super) fn parent(&self) -> Option<Entity<KnotWindow>> {
        self.parent.upgrade()
    }

    fn dispatch(&self, command: knot_protocol::Command, cx: &mut App) {
        if let Some(parent) = self.parent.upgrade() {
            parent.update(cx, |parent, cx| parent.dispatch_source(command, cx));
        }
    }

    /// The dialog's size: its width, and its content's height or the given
    /// one, within the limit.
    fn wanted(&self, content: Pixels, header: Pixels, cx: &App) -> Size<Pixels> {
        let zoom = zoom::factor(cx);
        let width = px(self.width.unwrap_or(design_system::list::PANEL_WIDTH) * zoom);
        let height = match self.height {
            Some(height) => px(height * zoom),
            None => header + content,
        };
        size(width.min(self.limit.width), height.min(self.limit.height))
    }
}

/// Ask the dialog for the size it wants once it differs.
fn fit(wanted: Size<Pixels>, window: &mut Window, cx: &mut App) {
    if window.viewport_size() != wanted {
        let handle = window.window_handle();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.resize(wanted));
        });
    }
}

impl Render for ModalWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom = zoom::factor(cx);
        window.set_rem_size(px(zoom::BASE_REM * zoom));
        let (toolbar, dropdown) = match self.parent.upgrade() {
            Some(parent) => parent.update(cx, |parent, cx| {
                let unavailable = parent.layout_unavailable(&self.view, cx);
                let shown = parent.shown_tools(cx);
                let toolbar = LayoutView::header_toolbar(&self.view, &unavailable, &shown, cx);
                (toolbar, parent.render_list_dropdown(window, cx))
            }),
            None => (None, None),
        };
        let current = self
            .parent
            .upgrade()
            .and_then(|parent| parent.read(cx).modal_title())
            .unwrap_or_else(|| self.title.clone());
        if self.title != current {
            window.set_window_title(&current);
            self.title = current.clone();
        }
        // A sheet has no title bar, so the modal shows its title; elsewhere
        // the dialog's title bar does.
        let title = cfg!(target_os = "macos").then_some(current);
        let header = if title.is_some() || toolbar.is_some() {
            px(design_system::toolbar::HEIGHT * zoom)
        } else {
            px(0.)
        };
        let theme = theme(cx);
        let this = cx.entity();
        div()
            .id("modal")
            .debug_selector(|| "modal".to_owned())
            .on_action(cx.listener(|this, source: &ProductCommandSource, _, cx| {
                this.dispatch(source.command(), cx)
            }))
            .on_action(
                cx.listener(|this, source: &ApplicationCommandSource, _, cx| {
                    this.dispatch(source.command(), cx)
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.paint_color(color::POPOVER_BACKGROUND))
            .text_color(theme.paint_color(color::TEXT))
            .when(header > px(0.), |modal| {
                modal.child(
                    div()
                        .flex_none()
                        .h(header)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pl(zoom::rems(design_system::space::XL))
                        .pr(zoom::rems(design_system::toolbar::EDGE_PADDING))
                        .text_size(zoom::rems(design_system::text::UI))
                        .children(title)
                        .children(toolbar),
                )
            })
            .child(
                // The content scrolls once the dialog cannot take its height.
                div()
                    .id("modal-content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .debug_selector(|| "modal-layout".to_owned())
                            .flex_none()
                            .child(self.view.clone())
                            .on_prepaint(move |bounds, window, cx| {
                                let wanted = this.read(cx).wanted(bounds.size.height, header, cx);
                                fit(wanted, window, cx)
                            }),
                    ),
            )
            .children(dropdown)
    }
}
