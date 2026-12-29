//! A long tree in a test window, for the benchmarks of drawing one.

use gpui::*;

use super::TreeView;
use crate::app::keys::Keystroke;
use knot_model::tree::TreeProviderIdentity;
use knot_protocol::{
    CommandArgumentValue, ExtensionId, ExtensionLifecycleId, TreeChildrenResponse,
    TreeCollapsibleState, TreeItem, TreeItemKind, TreeProviderRegistrationId,
};

/// A window showing a tree of flat rows, all loaded.
pub struct LongTree {
    cx: TestAppContext,
    window: WindowHandle<TreeView>,
}

impl LongTree {
    pub fn new(rows: usize) -> Self {
        let mut cx = TestAppContext::single();
        let window = cx.add_window(|_, cx| TreeView::new("example.long", "1", cx));
        let registration = TreeProviderRegistrationId::new(1);
        window
            .update(&mut cx, |tree, _, cx| {
                let provider = TreeProviderIdentity {
                    extension: ExtensionId::new(1),
                    lifecycle: ExtensionLifecycleId::new(1),
                    registration,
                };
                tree.register_provider("example.long", provider, Vec::new(), cx)
                    .unwrap();
                let applied = tree.apply_response(
                    TreeChildrenResponse {
                        registration,
                        window: "1".into(),
                        view: tree.instance_id(),
                        parent_id: None,
                        generation: tree.root_generation(),
                        result: Ok((0..rows).map(row).collect::<Vec<_>>().into()),
                    },
                    cx,
                );
                assert!(applied);
            })
            .unwrap();
        let mut tree = Self { cx, window };
        tree.draw();
        tree
    }

    /// Render the tree and paint the window.
    pub fn draw(&mut self) {
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
    }

    /// Press `key` in the tree and draw what it changed.
    pub fn press(&mut self, key: &str) {
        let keystroke = Keystroke::parse(key).unwrap();
        self.window
            .update(&mut self.cx, |tree, _, cx| tree.key_down(&keystroke, cx))
            .unwrap();
        self.draw();
    }
}

fn row(index: usize) -> TreeItem {
    TreeItem {
        id: format!("{index:040x}"),
        label: format!("Commit message number {index}"),
        label_styles: Vec::new(),
        description: None,
        tooltip: None,
        detail: None,
        detail_max_lines: None,
        bold: false,
        header: false,
        loading: false,
        icon: None,
        collapsible_state: TreeCollapsibleState::None,
        command: Some("example.open".into()),
        arguments: CommandArgumentValue::Null,
        kind: TreeItemKind::Item,
        selectable: true,
        muted: false,
        status_text: None,
        keys: None,
        icon_color: None,
        badge: None,
        actions: Vec::new(),
        draggable: false,
        drop_target: false,
        resource: None,
        pills: Vec::new(),
        graph: None,
        cells: vec!["Ada Lovelace".into(), "yesterday".into()],
        decoration: None,
        decoration_color: Default::default(),
        group_style: Default::default(),
    }
}
