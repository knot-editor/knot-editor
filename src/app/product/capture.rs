//! Window layout capture: what each tab's document, editor, or terminal
//! records of itself.

use knot_model::window_layout::{LayoutTab, WindowGeometry, WindowLayout};

use super::*;
use crate::app::workbench::WorkbenchTab;

impl KnotWindow {
    pub(super) fn capture_workbench(
        workbench: &Workbench,
        geometry: Option<WindowGeometry>,
        cx: &App,
    ) -> WindowLayout {
        WindowLayout::capture(workbench, geometry, |tab| {
            Self::capture_tab(workbench, tab, cx)
        })
    }

    /// Capture what recreates one tab in place. Tool and composite tabs, and
    /// terminals running a command, are not recorded.
    pub(super) fn capture_tab(
        workbench: &Workbench,
        tab: &WorkbenchTab,
        cx: &App,
    ) -> Option<LayoutTab> {
        Some(match tab.surface_id() {
            TabSurfaceId::Document(id) => {
                let documents = Self::documents(cx).read(cx);
                let document = documents.get(id);
                let model = document.map(|document| document.model().read(cx));
                LayoutTab::Document {
                    document: document.map(|document| document.identity().to_string()),
                    uri: document
                        .and_then(|document| document.resource_uri())
                        .map(ToString::to_string),
                    view: workbench
                        .editor(tab)
                        .map(|editor| editor.read(cx).editor().read(cx).view_state(cx))
                        .unwrap_or_default(),
                    language: model
                        .filter(|model| model.language_is_explicit())
                        .and_then(|model| model.language())
                        .map(ToString::to_string),
                    settings: document
                        .map(|document| {
                            crate::app::settings::document_values(document.identity(), cx)
                                .into_iter()
                                .collect()
                        })
                        .unwrap_or_default(),
                    pinned: tab.is_pinned(),
                }
            }
            TabSurfaceId::Tool(_) | TabSurfaceId::Composite(_) => return None,
            TabSurfaceId::Terminal(id) => {
                let session = cx
                    .global::<ApplicationTerminalSessions>()
                    .0
                    .borrow()
                    .sessions
                    .get(&id)
                    .cloned();
                if session.is_some_and(|session| session.read(cx).runs_command()) {
                    return None;
                }
                LayoutTab::Terminal {
                    directory: Self::terminal_session_directory(id, cx)
                        .and_then(|path| url::Url::from_directory_path(path).ok())
                        .map(String::from),
                    name: Self::terminal_session_explicit_name(id, cx),
                    pinned: tab.is_pinned(),
                }
            }
        })
    }
}
