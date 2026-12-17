//! A floating window: a native window with standard chrome that shows a
//! layout and belongs to no workbench window.
//!
//! It is not recorded in the session and is not one of the windows commands
//! target. Its close button and the keys of Close Tab and Close Window close
//! it; the application's commands and the editing commands run from it, from
//! keys and the menus, and it takes no other keys. Its width is given and its
//! height follows its content.

use super::*;
use crate::app::commands::declarations::registry;
use crate::app::commands::keymaps::ApplicationKeymaps;
use crate::app::convert::ThemePaint as _;
use crate::app::keys::Keystroke;
use crate::app::layout_view::LayoutView;
use crate::app::prepaint::PrepaintExt as _;
use crate::app::theme::{color, theme};
use crate::app::view_layout::{GroupSpec, Sizing};
use crate::app::workbench::CommandView;
use crate::app::{design_system, zoom};

/// What a floating window shows.
pub(super) struct FloatingSpec {
    /// Names the layout's view.
    pub id: &'static str,
    pub layout: GroupSpec,
    /// In logical pixels, which zoom scales.
    pub width: f32,
}

pub(crate) struct FloatingWindow {
    view: Entity<LayoutView>,
    width: f32,
    focus: FocusHandle,
    _activation: Subscription,
}

/// Whether the command `name` runs in a floating window: the application's
/// commands, the editing commands, and Close Tab, which closes it.
pub(super) fn runs_in_floating(name: &str) -> bool {
    name == CLOSE_TAB_COMMAND || super::key_routing::runs_under_modal(name)
}

/// Open a floating window showing `spec`, centered and active.
pub(super) fn open(
    spec: FloatingSpec,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<FloatingWindow>>> {
    // The height is a first guess that the content corrects once laid out.
    let bounds = Bounds::centered(None, size(px(spec.width), px(spec.width)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: false,
            traffic_light_position: None,
        }),
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |native_window, cx| {
        native_window.activate_window();
        let view = cx.new(|cx| LayoutView::new(spec.id, spec.id, Sizing::Natural, cx));
        view.update(cx, |view, cx| view.update(Some(spec.layout), None, cx));
        cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(native_window, cx);
            FloatingWindow {
                view,
                width: spec.width,
                focus,
                _activation: cx.observe_window_activation(native_window, |_, window, cx| {
                    if window.is_window_active() {
                        cx.defer(launch::refresh_menu_availability);
                    }
                }),
            }
        })
    })
}

impl FloatingWindow {
    /// The layout the window shows.
    #[cfg(test)]
    pub(crate) fn view(&self) -> &Entity<LayoutView> {
        &self.view
    }

    /// Run the command `keystroke` is bound to, when the window takes it;
    /// false otherwise, so the key goes on to the focused view.
    pub(super) fn key_down(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let matched = cx.global::<ApplicationKeymaps>().0.match_typed_limited(
            std::slice::from_ref(keystroke),
            None,
            &[],
            &|command| runs_in_floating(command.name.as_ref()),
            &|_| true,
        );
        let Some(command) = matched.exact else {
            return false;
        };
        self.run(command, window, cx);
        true
    }

    /// Run `command`: closing, minimizing, and zooming act on this window,
    /// the editing commands on its focused row of controls, and the other
    /// application commands in the workbench window activated last, or with
    /// none, on the application.
    fn run(&mut self, command: knot_protocol::Command, window: &mut Window, cx: &mut App) {
        let name = command.name.as_ref();
        match name {
            CLOSE_TAB_COMMAND | CLOSE_WINDOW_COMMAND => window.remove_window(),
            MINIMIZE_WINDOW_COMMAND => window.minimize_window(),
            ZOOM_WINDOW_COMMAND => window.zoom_window(),
            _ if !runs_in_floating(name) => {}
            _ if !registry().is_application_command(name) => {
                if let Some(CommandView::Controls(view)) =
                    self.view.read(cx).target().command_view()
                {
                    view.update(cx, |view, cx| view.handle_command(&command, cx));
                }
            }
            _ => match super::windows_by_activation(cx).into_iter().next() {
                Some(target) => target.update(cx, |target, cx| target.dispatch_source(command, cx)),
                None => {
                    launch::run_windowless(name, cx);
                }
            },
        }
    }
}

/// Ask the native window for the content's height once it differs, and for
/// `width` zoomed.
fn fit(width: f32, content: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let wanted = size(px(width * zoom::factor(cx)), content.size.height);
    if window.viewport_size() != wanted {
        let handle = window.window_handle();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.resize(wanted));
        });
    }
}

impl Render for FloatingWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = self.width;
        div()
            .id("floating")
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, source: &ProductCommandSource, window, cx| {
                    this.run(source.command(), window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, source: &ApplicationCommandSource, window, cx| {
                    this.run(source.command(), window, cx)
                }),
            )
            .size_full()
            .bg(theme(cx).paint_color(color::WINDOW_BACKGROUND))
            .text_color(theme(cx).paint_color(color::TEXT))
            .child(
                // Laid out at its own height, which the window then takes.
                div()
                    .debug_selector(|| "floating-content".to_owned())
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .py(zoom::rems(design_system::space::XXXL))
                    .child(self.view.clone())
                    .on_prepaint(move |bounds, window, cx| fit(width, bounds, window, cx)),
            )
    }
}
