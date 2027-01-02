//! A row action that started a command shows it running until the command
//! completes, and the row's other actions wait, in its context menu too.
use super::*;
use crate::app::tree_view::TreeView;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r#"
import { commands, workbench } from "knot";
let gate = null;
let slowCalls = 0;
let rows = ["a", "b"];
const actions = [
  { label: "Slow", command: "test.slow" },
  { label: "Fail", command: "test.slow-fail" },
  { label: "Both", command: "test.both", multiple: true, menuOnly: true },
];
const view = await workbench.registerView({
  id: "example.running",
  title: "Running",
  openSelection: "test.open-all",
  content: { kind: "tree", provider: {
    getChildren: (parentId) => parentId === null
      ? rows.map((id) => ({
          id, label: id, collapsibleState: "none", arguments: id,
          actions: actions.map((action) => ({ ...action, arguments: id })),
        }))
      : [],
  } },
});
const slow = (fail) => async () => {
  slowCalls++;
  await new Promise((resolve) => { gate = resolve; });
  if (fail) throw new Error("slow failure");
};
await commands.register("test.slow", slow(false));
await commands.register("test.slow-fail", slow(true));
const write = (name, args) => workbench.writeClipboardText(`${name} ${JSON.stringify(args)}`);
await commands.register("test.both", async ({ arguments: args }) => {
  await write("both", args);
  await new Promise((resolve) => { gate = resolve; });
});
await commands.register("test.open-all", ({ arguments: args }) => write("open", args));
await commands.register("test.release", async () => { gate(); });
await commands.register("test.drop-a", async () => { rows = ["b"]; await view.invalidate(null); });
await commands.register("test.expect-slow-calls", async ({ arguments: [count] }) => {
  if (slowCalls !== count) throw new Error(`slow calls: ${slowCalls}`);
});
"#;

struct Fixture {
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    tree: Entity<TreeView>,
}

impl Fixture {
    fn start(cx: &mut TestAppContext) -> Self {
        let documents = install_globals(cx);
        cx.update(super::super::bind_product_keys);
        let host = cx.update(install_host);
        let document = cx.update(|cx| create_untitled_document(&documents, cx));
        let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
        let (window, native_window) = product_window(document, model, cx);
        let key = ExtensionKey::new(ExtensionId::new(992), ExtensionLifecycleId::new(1));
        let loaded = Arc::new(Mutex::new(None));
        let result = loaded.clone();
        host.update(cx, |host, cx| {
            let execution = host.load_test_source(key, SOURCE).unwrap();
            cx.spawn(async move |_, _| {
                *result.lock().unwrap() = Some(execution.await.map(|_| ()));
            })
            .detach();
        });
        wait_for_api_condition(cx, |_| loaded.lock().unwrap().is_some());
        loaded.lock().unwrap().take().unwrap().unwrap();
        let tree = wait_for_contributed_view(&window, "example.running", cx);
        wait_for_api_condition(cx, |cx| tree.read(cx).root_labels().len() == 2);
        let fixture = Self {
            window,
            native_window,
            tree,
        };
        cx.update_window(native_window, |_, native_window, cx| {
            let handle = fixture.tree.focus_handle(cx);
            handle.focus(native_window, cx);
            focus_view(&handle, native_window, cx);
        })
        .unwrap();
        settle(cx);
        fixture
    }

    /// Click the row's action running `command`.
    fn invoke(&self, row: &str, command: &str, cx: &mut TestAppContext) {
        let action = cx
            .read(|cx| self.tree.read(cx).actions_for_row_for_test(row))
            .into_iter()
            .find(|action| action.command == command)
            .unwrap();
        cx.update_window(self.native_window, |_, _, cx| {
            self.tree.update(cx, |tree, cx| {
                tree.invoke_action(vec![row.to_owned()], action, cx)
            });
        })
        .unwrap();
        settle(cx);
    }

    fn running(&self, row: &str, cx: &TestAppContext) -> Option<String> {
        cx.read(|cx| self.tree.read(cx).running_for_test(row))
    }

    fn wait_until_running(&self, row: &str, command: &str, cx: &mut TestAppContext) {
        wait_for_api_condition(cx, |cx| {
            self.tree.read(cx).running_for_test(row).as_deref() == Some(command)
        });
    }

    fn wait_until_idle(&self, row: &str, cx: &mut TestAppContext) {
        wait_for_api_condition(cx, |cx| self.tree.read(cx).running_for_test(row).is_none());
    }

    fn run(&self, name: &'static str, cx: &mut TestAppContext) {
        let execution = dispatch_product_command(&self.window, self.native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
        settle(cx);
    }

    fn right_click(&self, index: usize, cx: &mut TestAppContext) {
        cx.refresh().unwrap();
        let selector: &'static str = ["extension-tree-row-0", "extension-tree-row-1"][index];
        let mut window_cx = VisualTestContext::from_window(self.native_window, cx);
        let row = window_cx.debug_bounds(selector).unwrap().center();
        window_cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
        window_cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::default());
        settle(cx);
    }

    fn press(&self, keys: &str, cx: &mut TestAppContext) {
        cx.refresh().unwrap();
        cx.simulate_keystrokes(self.native_window, keys);
        settle(cx);
    }

    fn expect_slow_calls(&self, count: f64, cx: &mut TestAppContext) {
        let target = cx
            .update_window(self.native_window, |_, _, cx| {
                self.window
                    .update(cx, |window, cx| window.capture_command_target(cx))
            })
            .unwrap();
        let dispatcher = cx.read(|cx| cx.global::<ApplicationProductCommands>().0.clone());
        let execution = dispatcher.update(cx, |dispatcher, cx| {
            dispatcher.dispatch(
                Command {
                    name: "test.expect-slow-calls".into(),
                    arguments: CommandArgumentValue::Array(vec![CommandArgumentValue::Number(
                        count,
                    )]),
                },
                target,
                cx,
            )
        });
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    }
}

#[gpui::test]
fn a_row_action_runs_until_its_command_completes_and_the_row_waits(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.invoke("a", "test.slow", cx);
    fixture.wait_until_running("a", "test.slow", cx);
    // The other row is its own owner.
    assert_eq!(fixture.running("b", cx), None);

    // Neither the running action nor its siblings start anything.
    fixture.invoke("a", "test.slow", cx);
    fixture.invoke("a", "test.slow-fail", cx);
    fixture.expect_slow_calls(1., cx);

    fixture.run("test.release", cx);
    fixture.wait_until_idle("a", cx);
}

#[gpui::test]
fn the_state_ends_when_the_command_fails_or_the_row_goes_away(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    fixture.invoke("a", "test.slow-fail", cx);
    fixture.wait_until_running("a", "test.slow-fail", cx);
    fixture.run("test.release", cx);
    fixture.wait_until_idle("a", cx);

    fixture.invoke("a", "test.slow", cx);
    fixture.wait_until_running("a", "test.slow", cx);
    fixture.run("test.drop-a", cx);
    wait_for_api_condition(cx, |cx| fixture.tree.read(cx).root_labels() == ["b"]);
    // The state outlives the row until the command completes.
    assert_eq!(fixture.running("a", cx).as_deref(), Some("test.slow"));
    fixture.run("test.release", cx);
    fixture.wait_until_idle("a", cx);
}

#[gpui::test]
fn the_context_menu_follows_the_row_both_ways(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    // Starting from the menu marks the row's inline action.
    fixture.right_click(0, cx);
    fixture.press("down enter", cx);
    fixture.wait_until_running("a", "test.slow", cx);
    assert!(!cx.read(|cx| fixture.tree.read(cx).context_menu_open()));

    // A menu opened meanwhile has every action disabled, which Enter skips.
    fixture.right_click(0, cx);
    assert!(cx.read(|cx| fixture.tree.read(cx).context_menu_open()));
    fixture.press("down enter", cx);
    fixture.expect_slow_calls(1., cx);
    fixture.press("escape", cx);

    fixture.run("test.release", cx);
    fixture.wait_until_idle("a", cx);
}

#[gpui::test]
fn an_action_on_several_rows_runs_on_all_of_them(cx: &mut TestAppContext) {
    let fixture = Fixture::start(cx);
    let clipboard = |text: &'static str, cx: &mut TestAppContext| {
        wait_for_api_condition(cx, |cx| {
            cx.read_from_clipboard()
                .is_some_and(|item| item.text().as_deref() == Some(text))
        });
    };
    let menu =
        |cx: &TestAppContext| cx.read(|cx| fixture.tree.read(cx).context_menu_rows_for_test(cx));
    let select_both = |cx: &mut TestAppContext| {
        fixture
            .tree
            .update(cx, |tree, cx| tree.select_items(&["a", "b"], cx));
    };
    select_both(cx);
    fixture.press("enter", cx);
    clipboard(r#"open ["a","b"]"#, cx);

    // The menu of the selection offers only what takes several rows, and
    // keeps them selected.
    fixture.right_click(0, cx);
    assert_eq!(menu(cx), ["Both"]);
    let selected = cx.read(|cx| fixture.tree.read(cx).selection().ids.clone());
    assert_eq!(selected, ["a", "b"]);
    fixture.press("down enter", cx);
    clipboard(r#"both ["a","b"]"#, cx);
    fixture.wait_until_running("a", "test.both", cx);
    fixture.wait_until_running("b", "test.both", cx);

    // The keyboard opens the same menu, which waits for the command.
    fixture.press("shift-f10", cx);
    assert_eq!(menu(cx), ["(Both)"]);
    fixture.press("escape", cx);
    fixture.run("test.release", cx);
    fixture.wait_until_idle("a", cx);
    fixture.wait_until_idle("b", cx);

    // A row outside the selection has its own menu, whose command still
    // receives an array.
    fixture
        .tree
        .update(cx, |tree, cx| assert!(tree.select_item("a", cx)));
    fixture.right_click(1, cx);
    assert_eq!(menu(cx), ["Slow", "Fail", "Both"]);
    fixture.press("down down down enter", cx);
    clipboard(r#"both ["b"]"#, cx);
    fixture.wait_until_running("b", "test.both", cx);
    assert_eq!(fixture.running("a", cx), None);
    fixture.run("test.release", cx);
    fixture.wait_until_idle("b", cx);
}
