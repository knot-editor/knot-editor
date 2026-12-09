//! Generated views: a composite over a read-only package buffer whose lines
//! run commands on Enter or a click, and which closes without prompting.
use super::*;
use crate::app::commands::dispatch::{CLOSE_TAB_COMMAND, CLOSE_WINDOW_COMMAND};
use crate::app::editor::EditorView;
use crate::test_support::settle;
use gpui::{Modifiers, MouseButton, VisualTestContext};
use knot_model::workbench::TabSurfaceId;
use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};

const SOURCE: &str = r#"
import { buffers, commands, workbench } from "knot";
const expectTypeError = async (operation, message) => {
  try { await operation(); } catch (error) {
    if (error instanceof TypeError && error.message === message) return;
    throw error;
  }
  throw new Error(`expected ${message}`);
};
const view = await workbench.registerComposite({ id: "lines.view" });
let buffer;
await commands.register("lines.hit", async ({ editor, arguments: args }) => {
  await workbench.writeClipboardText(JSON.stringify({ args, editor: editor !== null }));
});
await commands.register("lines.open", async () => {
  buffer = await buffers.create({ readOnly: true });
  await buffer.setText("results\n  1: one\n  2: two\n", {
    lineActions: [null, { name: "lines.hit", arguments: { id: 1 } }, "lines.hit"],
  });
  await view.open({
    title: "Results",
    preview: true,
    layout: { type: "column", children: [{ type: "editor", buffer, gutter: false }] },
  });
});
await commands.register("lines.clear", async () => {
  await buffer.setText("results\n  1: one\n  2: two\n");
});
await commands.register("lines.invalid", async () => {
  const editable = await buffers.create({});
  await expectTypeError(
    () => editable.setText("one\n", { lineActions: ["lines.hit"] }),
    "line actions need a read-only buffer",
  );
  await expectTypeError(
    () => buffer.setText("one", { lineActions: ["lines.hit", "lines.hit"] }),
    "lineActions has more entries than lines",
  );
  await expectTypeError(
    () => buffer.setText("one", { lineActions: [7] }),
    "contribution command must be a name or { name, arguments }",
  );
});
"#;

struct Fixture {
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    host: Entity<crate::app::extensions::host::ProductExtensionHost>,
    key: ExtensionKey,
}

impl Fixture {
    fn new(cx: &mut TestAppContext) -> Self {
        let documents = install_globals(cx);
        cx.update(crate::app::commands::keymaps::install);
        let document = cx.update(|cx| create_untitled_document(&documents, cx));
        let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
        let (window, native_window) = product_window(document, model, cx);
        let host = cx.update(crate::app::extensions::host::install);
        let key = ExtensionKey::new(ExtensionId::new(733), ExtensionLifecycleId::new(1));
        host.update(cx, |host, cx| {
            let execution = host.load_test_source(key, SOURCE).unwrap();
            cx.spawn(async move |_, _| execution.await.unwrap())
                .detach();
        });
        wait_for_api_condition(cx, |cx| {
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve("lines.invalid")
                .is_ok()
        });
        let fixture = Self {
            window,
            native_window,
            host,
            key,
        };
        fixture.run("lines.open", cx);
        cx.refresh().unwrap();
        settle(cx);
        fixture
    }

    fn run(&self, name: &'static str, cx: &mut TestAppContext) {
        let execution = dispatch_product_command(&self.window, self.native_window, name, cx);
        assert_eq!(
            wait_for_command(execution, cx),
            CommandOutcome::Completed,
            "{name}"
        );
        settle(cx);
    }

    fn editor(&self, cx: &TestAppContext) -> Entity<EditorView> {
        cx.read(|cx| {
            let workbench = self.window.read(cx).workbench.read(cx);
            let tab = workbench
                .tabs()
                .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                .unwrap();
            workbench.composite_view(tab).unwrap().read(cx).leaves()[0]
                .editor()
                .unwrap()
                .clone()
        })
    }

    fn composite_tabs(&self, cx: &TestAppContext) -> usize {
        cx.read(|cx| {
            self.window
                .read(cx)
                .workbench
                .read(cx)
                .tabs()
                .filter(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                .count()
        })
    }

    fn clear_clipboard(cx: &mut TestAppContext) {
        cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new())));
    }

    /// What the line command last wrote, once it has.
    fn hit(cx: &mut TestAppContext) -> serde_json::Value {
        let mut seen = None;
        crate::test_support::wait_until(cx, |cx| {
            seen = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .filter(|text| !text.is_empty());
            seen.is_some()
        });
        serde_json::from_str(&seen.unwrap()).unwrap()
    }

    fn no_hit(cx: &mut TestAppContext) {
        settle(cx);
        let text = cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(text.filter(|text| !text.is_empty()), None);
    }

    fn press(&self, keys: &str, cx: &mut TestAppContext) {
        cx.refresh().unwrap();
        cx.simulate_keystrokes(self.native_window, keys);
        crate::app::product::driver::settle_window(&self.window, cx);
    }

    fn contexts(&self, cx: &TestAppContext) -> Vec<String> {
        let editor = self.editor(cx);
        cx.read(|cx| {
            editor
                .read(cx)
                .editor()
                .read(cx)
                .live_key_contexts(cx)
                .into_iter()
                .map(str::to_owned)
                .collect()
        })
    }
}

#[gpui::test]
fn enter_runs_the_command_of_the_caret_line(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    // The header has no command, so its line holds no line action context
    // and Enter does nothing to the read-only text.
    assert!(!fixture.contexts(cx).contains(&"lineAction".to_owned()));
    Fixture::clear_clipboard(cx);
    fixture.press("enter", cx);
    Fixture::no_hit(cx);

    fixture.press("down", cx);
    assert!(fixture.contexts(cx).contains(&"lineAction".to_owned()));
    fixture.press("enter", cx);
    assert_eq!(
        Fixture::hit(cx),
        serde_json::json!({ "args": { "id": 1 }, "editor": true })
    );

    // A command given by name runs with no arguments.
    Fixture::clear_clipboard(cx);
    fixture.press("down enter", cx);
    assert_eq!(
        Fixture::hit(cx),
        serde_json::json!({ "args": null, "editor": true })
    );
    let editor = fixture.editor(cx);
    let text = cx.read(|cx| editor.read(cx).model().read(cx).text());
    assert_eq!(text, "results\n  1: one\n  2: two\n");
}

#[gpui::test]
fn a_replacement_without_line_actions_removes_them(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.press("down", cx);
    assert!(fixture.contexts(cx).contains(&"lineAction".to_owned()));
    fixture.run("lines.clear", cx);
    assert!(!fixture.contexts(cx).contains(&"lineAction".to_owned()));
    Fixture::clear_clipboard(cx);
    fixture.press("enter", cx);
    Fixture::no_hit(cx);
}

#[gpui::test]
fn line_actions_are_refused_on_editable_buffers_and_past_the_last_line(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.run("lines.invalid", cx);
}

#[gpui::test]
fn a_click_runs_the_command_of_the_clicked_line_and_a_drag_selects(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let editor = fixture.editor(cx);
    let at =
        |line, cx: &TestAppContext| cx.read(|cx| editor.read(cx).click_point_for_test(None, line));

    Fixture::clear_clipboard(cx);
    let point = at(1, cx);
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    visual.simulate_click(point, Modifiers::default());
    settle(&mut visual);
    assert_eq!(
        Fixture::hit(cx),
        serde_json::json!({ "args": { "id": 1 }, "editor": true })
    );

    // The header runs nothing.
    Fixture::clear_clipboard(cx);
    let point = at(0, cx);
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    visual.simulate_click(point, Modifiers::default());
    settle(&mut visual);
    Fixture::no_hit(cx);

    // A press that drags into a selection runs nothing.
    let (start, end) = (at(1, cx), at(2, cx));
    let mut visual = VisualTestContext::from_window(fixture.native_window, cx);
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    settle(&mut visual);
    Fixture::no_hit(cx);
    assert!(cx.read(|cx| editor.read(cx).editor().read(cx).has_selection()));
}

#[gpui::test]
fn the_view_opens_as_a_preview_and_closes_without_a_prompt(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    assert_eq!(fixture.composite_tabs(cx), 1);
    cx.read(|cx| {
        let workbench = fixture.window.read(cx).workbench.read(cx);
        let pane = workbench.focused_pane().unwrap();
        assert!(matches!(
            pane.active_tab().surface_id(),
            TabSurfaceId::Composite(_)
        ));
        assert!(pane.active_tab().is_preview());
    });

    let close = dispatch_product_command(
        &fixture.window,
        fixture.native_window,
        CLOSE_TAB_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(close, cx), CommandOutcome::Completed);
    assert!(!cx.has_pending_prompt());
    assert_eq!(fixture.composite_tabs(cx), 0);

    // Unloading the package closes the view it opened.
    fixture.run("lines.open", cx);
    assert_eq!(fixture.composite_tabs(cx), 1);
    fixture
        .host
        .update(cx, |host, cx| host.unload(fixture.key, cx).unwrap());
    settle(cx);
    assert_eq!(fixture.composite_tabs(cx), 0);
}

#[gpui::test]
fn closing_the_window_does_not_prompt_for_the_view(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let close = dispatch_product_command(
        &fixture.window,
        fixture.native_window,
        CLOSE_WINDOW_COMMAND,
        cx,
    );
    settle(cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(wait_for_command(close, cx), CommandOutcome::Completed);
}
