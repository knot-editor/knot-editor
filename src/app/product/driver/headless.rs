//! Windows without a native window, for tests.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Context, Entity, EntityId, WindowOptions};

use super::super::window_host::{ApplicationWindowHost, NativeWindows, WindowHost, window_host};
use super::super::{ApplicationWindows, Focus, KnotWindow, native_window};

/// Shows windows in no native window, and does for them what a native window
/// reports back: activation and the focused tab. It owns each window it shows
/// until the window ends, as its native window would, and treats every other
/// window as [`NativeWindows`] does.
#[derive(Default)]
pub(in crate::app::product) struct HeadlessWindows(RefCell<Vec<Entity<KnotWindow>>>);

impl HeadlessWindows {
    /// Show windows headless from now on, keeping those that already are.
    pub(in crate::app::product) fn install(cx: &mut App) {
        if !Self::installed(cx) {
            cx.set_global(ApplicationWindowHost(Rc::new(Self::default())));
        }
    }

    /// Whether the application shows its windows headless.
    pub(super) fn installed(cx: &App) -> bool {
        let host: &dyn std::any::Any = &*window_host(cx);
        host.is::<Self>()
    }

    /// Whether `window` is shown here and no native window took it over.
    fn shows(&self, window: EntityId, cx: &App) -> bool {
        native_window(window, cx).is_none()
            && self
                .0
                .borrow()
                .iter()
                .any(|shown| shown.entity_id() == window)
    }
}

impl WindowHost for HeadlessWindows {
    fn show(&self, window: Entity<KnotWindow>, options: WindowOptions, cx: &mut App) {
        self.0.borrow_mut().push(window.clone());
        window.update(cx, |window, cx| window.observe_application(cx));
        if options.focus {
            self.activate(window.entity_id(), cx);
        }
    }

    fn activate(&self, window: EntityId, cx: &mut App) {
        if !self.shows(window, cx) {
            return NativeWindows.activate(window, cx);
        }
        cx.global::<ApplicationWindows>().activate(window);
        crate::app::extensions::host::application_changed(cx);
    }

    fn focus_changed(&self, window: &mut KnotWindow, cx: &mut Context<KnotWindow>) {
        if self.shows(cx.entity_id(), cx) {
            record_focused_tab(window, cx);
        } else {
            NativeWindows.focus_changed(window, cx);
        }
    }

    fn ended(&self, window: EntityId) {
        self.0
            .borrow_mut()
            .retain(|shown| shown.entity_id() != window);
    }
}

/// Remember the focused editor tab, as a native window's focus event does.
fn record_focused_tab(window: &mut KnotWindow, cx: &App) {
    if window.focus != Focus::Workbench {
        return;
    }
    let Some(pane) = window.workbench.read(cx).focused_pane() else {
        return;
    };
    let (tab, document) = (pane.active_tab_id(), pane.active_tab().document_id());
    let leaf_is_editor = window.leaf_is_editor(pane.active_tab(), cx);
    if let Some(document) = document {
        window.last_focused_document = Some(document);
    }
    if leaf_is_editor {
        window.last_focused_editor_tab = Some(tab);
    }
}
