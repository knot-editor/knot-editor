//! A left dock tool for tests of the workbench, standing in for the
//! contributed explorer, which the knot crate's tests do not load.

#[cfg(test)]
use std::rc::Rc;

use gpui::{App, AppContext, Context, Entity, TestAppContext};
#[cfg(test)]
use gpui::{EntityId, WindowOptions};

#[cfg(test)]
use crate::app::product::window_host::{ApplicationWindowHost, WindowHost, window_host};
use crate::app::product::{KnotWindow, window_id};
#[cfg(test)]
use crate::app::product::{OpenRequest, OpenTarget, operations};
use crate::app::workbench::{ExtensionView, Slot, ToolContent, ToolFrameId};

/// The stable ID of the tool `ensure_test_tool` registers.
pub(in crate::app::product) const TEST_TOOL_ID: &str = "test.tool";

/// Register the test tool in every window shown from now on, as a contributed
/// view would. It wraps the window host that is set, so a headless host goes in
/// first: `HeadlessWindows` does not recognize itself once wrapped.
#[cfg(test)]
pub(in crate::app::product) fn install_test_tool_windows(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let host = TestToolWindows(window_host(cx));
        cx.set_global(ApplicationWindowHost(Rc::new(host)));
    });
}

/// A window host that gives each window it shows the test tool.
#[cfg(test)]
struct TestToolWindows(Rc<dyn WindowHost>);

#[cfg(test)]
impl WindowHost for TestToolWindows {
    fn show(&self, window: Entity<KnotWindow>, options: WindowOptions, cx: &mut App) {
        window.update(cx, |window, cx| window.ensure_test_tool(false, cx));
        self.0.show(window, options, cx);
    }

    fn activate(&self, window: EntityId, cx: &mut App) {
        self.0.activate(window, cx);
    }

    fn focus_changed(&self, window: &mut KnotWindow, cx: &mut Context<KnotWindow>) {
        self.0.focus_changed(window, cx);
    }

    fn ended(&self, window: EntityId) {
        self.0.ended(window);
    }
}

/// Toggle the left test tool as the explorer's toggle command did, registering
/// it first.
pub(in crate::app::product) fn toggle_test_tool(
    window: &Entity<KnotWindow>,
    cx: &mut TestAppContext,
) {
    window.update(cx, |window, cx| {
        window.ensure_test_tool(false, cx);
        window.toggle_tool(TEST_TOOL_ID, cx);
    });
    super::settle(cx);
}

impl KnotWindow {
    /// Register the test tool in this window, shown when `show` is set.
    pub(in crate::app::product) fn ensure_test_tool(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.test_tool_frame(cx).is_some() {
            return;
        }
        let window = window_id(cx.entity_id());
        let tree = cx.new(|cx| crate::app::tree_view::TreeView::new(TEST_TOOL_ID, window, cx));
        let stored = Self::stored_tool_layout(cx);
        self.workbench.update(cx, |workbench, _| {
            let previous = workbench.focused_pane_id();
            let id = workbench.register_tool(
                TEST_TOOL_ID,
                "Test Tool",
                ToolContent::Extension(ExtensionView::Tree(tree)),
                Slot::LeftTop,
            );
            workbench.set_tool_order(id, 0);
            workbench.place_registered_tool(id, stored.as_ref(), true);
            if show {
                workbench.show_tool(id);
            }
            if let Some(pane) = previous {
                workbench.focus_pane(pane);
            }
        });
    }

    /// The tree of the tool `ensure_test_tool` registers.
    #[cfg(test)]
    pub(in crate::app::product) fn test_tool_tree(
        &self,
        cx: &App,
    ) -> Entity<crate::app::tree_view::TreeView> {
        let frame = self
            .test_tool_frame(cx)
            .expect("the test tool is registered");
        match self.workbench.read(cx).tool_content(frame) {
            Some(ToolContent::Extension(ExtensionView::Tree(tree))) => tree.clone(),
            _ => panic!("the test tool shows a tree"),
        }
    }

    /// Open a file the way a click in a tool would: as a preview or a tab,
    /// beside the tool's own tab.
    #[cfg(test)]
    pub(in crate::app::product) fn open_from_test_tool(
        &mut self,
        uri: crate::app::resource::ResourceUri,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        let frame = self
            .test_tool_frame(cx)
            .expect("the test tool is registered");
        let (pane, tab) = self
            .workbench
            .read(cx)
            .tool_tab(frame)
            .expect("the test tool is shown");
        let target = OpenTarget::at(cx.weak_entity(), &self.workbench, pane, tab, cx);
        drop(self.start_open_operation_with(
            OpenRequest::from_uri_for_product(uri),
            target,
            operations::OpenOptions {
                preview,
                ..Default::default()
            },
            cx,
        ));
    }

    pub(in crate::app::product) fn test_tool_frame(&self, cx: &App) -> Option<ToolFrameId> {
        self.workbench.read(cx).tool_by_stable_id(TEST_TOOL_ID)
    }
}
