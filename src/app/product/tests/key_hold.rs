//! Ordered key delivery around key-invoked extension commands.
use super::*;
use crate::app::editor::{EditorView, Reveal};
use crate::test_support::{advance, settle};
use gpui::EntityInputHandler;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r#"
    import { commands, keymaps, workbench } from "knot";
    await commands.register("hold.home", async ({ editor }) => {
      await workbench.writeClipboardText("home");
      await editor.setSelection({ anchor: 0, caret: 0 });
    });
    await commands.register("hold.enter", ({ editor }) => editor.setKeyContext("modal", true));
    await commands.register("hold.left", async ({ editor }) => {
      const { caret } = await editor.selection();
      await editor.setSelection({ anchor: caret - 1, caret: caret - 1 });
    });
    await commands.register("hold.ask", async () => {
      const input = await workbench.showInput({ title: "Ask" });
      await workbench.writeClipboardText(input.kind === "accepted" ? input.value : "dismissed");
    });
    keymaps.bind("f6", "hold.ask");
    await commands.register("hold.recall", async () => {
      const input = await workbench.showInput({
        title: "Recall",
        history: ["foo bar", "baz"],
        onChange: () => ({ items: [{ label: "own", value: "own" }] }),
      });
      const highlighted = input.kind === "accepted" ? input.highlighted : "";
      await workbench.writeClipboardText(input.kind === "accepted" ? `${input.value}|${highlighted}` : "dismissed");
    });
    keymaps.bind("f5", "hold.recall");
    await commands.register("hold.bar", async ({ editor }) => {
      await editor.openBar("recall", { fields: [{ id: "query", history: ["older", "old"] }] });
      await editor.focusBarField("recall", "query");
    });
    keymaps.bind("f4", "hold.bar");
    // A picker whose rows wait for a clipboard write, which a test can hold,
    // then a new document for what was picked.
    await commands.register("hold.open", async () => {
      const picked = await workbench.showPicker({
        title: "Open",
        onQuery: async (query) => {
          await workbench.writeClipboardText(`rows ${query}`);
          return [{ id: query, label: query }];
        },
      });
      if (picked.kind === "selected") await commands.invoke("file.new");
    });
    keymaps.bind("f9", "hold.open");
    keymaps.bind("f8", "hold.home");
    keymaps.bind("f7", "hold.enter");
    keymaps.bind("h", "hold.left", { view: "editor", context: "modal" });
    const typed = [];
    // Typing "i" leaves the context, so later keys type natively.
    await commands.register("hold.text", async ({ editor, arguments: args }) => {
      typed.push(args.text);
      if (args.text === "i") await editor.setKeyContext("modal", false);
    });
    await commands.register("hold.report", () => workbench.writeClipboardText(typed.join(",")));
    keymaps.bindText("hold.text", { view: "editor", context: "modal" });
"#;

const KEY: ExtensionKey = ExtensionKey::new(ExtensionId::new(732), ExtensionLifecycleId::new(1));

struct Fixture {
    host: Entity<crate::app::extensions::host::ProductExtensionHost>,
    window: Entity<KnotWindow>,
    native_window: Option<gpui::AnyWindowHandle>,
    model: Entity<Buffer>,
    editor: Entity<EditorView>,
}

/// One editor showing `text` with the caret at its end, focused, with the
/// fixture package loaded.
fn fixture(text: &str, cx: &mut TestAppContext) -> Fixture {
    fixture_in(text, false, cx)
}

/// The same, in a native window, for tests of platform text input.
fn windowed_fixture(text: &str, cx: &mut TestAppContext) -> Fixture {
    fixture_in(text, true, cx)
}

fn fixture_in(text: &str, windowed: bool, cx: &mut TestAppContext) -> Fixture {
    let documents = install_globals(cx);
    cx.update(super::super::bind_product_keys);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(KEY, SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        keymap_command(cx, "f8", Some("editor")).as_deref() == Some("hold.home")
    });
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Held", model.clone(), cx)
    });
    let (window, native_window) = if windowed {
        let (window, native_window) = product_window(document, model.clone(), cx);
        (window, Some(native_window))
    } else {
        (headless_window(document, model.clone(), cx), None)
    };
    let editor = focused_editor(&window, cx);
    let end = text.len();
    focus_editor(&editor, end, &window, cx);
    Fixture {
        host,
        native_window,
        window,
        model,
        editor,
    }
}

fn focused_editor(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Entity<EditorView> {
    cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .unwrap()
            .clone()
    })
}

fn focus_editor(
    editor: &Entity<EditorView>,
    caret: usize,
    window: &Entity<KnotWindow>,
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        editor.update(cx, |editor, cx| {
            editor.editor().clone().update(cx, |editor, cx| {
                editor.set_selection(caret, caret, Reveal::Nearest, cx)
            });
        });
        let handle = editor.focus_handle(cx);
        window.update(cx, |window, cx| window.focus_view(&handle, cx));
    });
}

impl Fixture {
    fn keys(&self, keys: &str, cx: &mut TestAppContext) {
        match self.native_window {
            Some(native_window) => cx.simulate_keystrokes(native_window, keys),
            None => {
                for key in keys.split_whitespace() {
                    let keystroke = crate::app::keys::Keystroke::parse(key).unwrap();
                    self.window
                        .update(cx, |window, cx| window.press_key(keystroke, cx));
                    crate::test_support::park(cx);
                }
            }
        }
    }

    fn input(&self, text: &str, cx: &mut TestAppContext) {
        match self.native_window {
            Some(native_window) => cx.simulate_input(native_window, text),
            // Typing delivers one character at a time.
            None => {
                for character in text.chars() {
                    type_text(&self.window, &character.to_string(), cx);
                }
            }
        }
    }

    fn text(&self, cx: &mut TestAppContext) -> String {
        cx.read(|cx| self.model.read(cx).text())
    }

    fn holds_keys(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| self.window.read(cx).holds_keys())
    }

    fn focused_text(&self, cx: &mut TestAppContext) -> String {
        let editor = focused_editor(&self.window, cx);
        cx.read(|cx| editor.read(cx).editor().read(cx).model().read(cx).text())
    }

    /// Open the `hold.open` picker and type `query` into it, with its rows
    /// for `query` shown when `answer` is set and still pending otherwise.
    fn open_picker(&self, query: &str, answer: bool, cx: &mut TestAppContext) {
        self.ask_query("f9", cx);
        assert!(self.picker_labels_now(cx).is_empty());
        self.answer_query(cx);
        wait_for_api_condition(cx, |cx| self.picker_labels(cx) == [""]);
        self.ask_query(query, cx);
        assert_eq!(self.picker_labels_now(cx), [""], "the rows are pending");
        if answer {
            self.answer_query(cx);
            wait_for_api_condition(cx, |cx| self.picker_labels(cx) == [query]);
        }
    }

    /// Press `keys`, which make the picker ask for rows, and hold the answer.
    fn ask_query(&self, keys: &str, cx: &mut TestAppContext) {
        self.host.update(cx, |host, _| host.hold_clipboard_writes());
        self.keys(keys, cx);
        wait_for_api_condition(cx, |cx| {
            self.host.read(cx).pending_view_request_count() == 1
        });
    }

    /// Let the rows held by [`Self::ask_query`] arrive.
    fn answer_query(&self, cx: &mut TestAppContext) {
        self.host
            .update(cx, |host, cx| host.release_view_requests(cx));
    }

    fn picker_labels_now(&self, cx: &mut TestAppContext) -> Vec<String> {
        settle(cx);
        cx.read(|cx| self.picker_labels(cx))
    }

    fn picker_labels(&self, cx: &gpui::App) -> Vec<String> {
        let Some(crate::app::transient::TransientSurface::Picker(picker)) = self
            .window
            .read(cx)
            .transient
            .as_ref()
            .and_then(|active| active.surface.as_ref())
        else {
            return Vec::new();
        };
        let picker = picker.read(cx);
        picker
            .visible_entries()
            .into_iter()
            .map(|entry| picker.entry(entry).label.clone())
            .collect()
    }

    /// Confirm the palette entry that best matches `query`.
    fn run_from_palette(&self, query: &str, cx: &mut TestAppContext) {
        let picker = self.window.update(cx, |window, cx| {
            window.open_command_palette(cx);
            window.command_palette.as_ref().unwrap().picker().clone()
        });
        picker.update(cx, |picker, cx| picker.set_query(query, cx));
        self.keys("enter", cx);
    }

    fn settle(&self, cx: &mut TestAppContext) {
        wait_for_api_condition(cx, |cx| !self.window.read(cx).holds_keys());
    }
}

fn wait_for_clipboard_text(expected: &str, cx: &mut TestAppContext) {
    wait_for_api_condition(cx, |cx| {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref()
            == Some(expected)
    });
}

#[gpui::test]
fn keys_after_enter_on_current_rows_reach_the_opened_document(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture.open_picker("a", true, cx);
    fixture.keys("enter b c", cx);
    fixture.settle(cx);
    assert_ne!(focused_editor(&fixture.window, cx), fixture.editor);
    assert_eq!(fixture.focused_text(cx), "bc");
    assert_eq!(fixture.text(cx), "xyz");
}

#[gpui::test]
fn keys_after_enter_on_pending_rows_reach_the_opened_document(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture.open_picker("a", false, cx);
    fixture.keys("enter b c", cx);
    // The timeout waits for the picker to confirm.
    advance(cx, super::super::key_hold::KEY_HOLD_TIMEOUT * 2);
    assert!(fixture.holds_keys(cx));
    fixture.answer_query(cx);
    fixture.settle(cx);
    assert_ne!(focused_editor(&fixture.window, cx), fixture.editor);
    assert_eq!(fixture.focused_text(cx), "bc");
    assert_eq!(fixture.text(cx), "xyz");
}

#[gpui::test]
fn escape_at_a_pending_picker_dismisses_it_and_drops_the_held_keys(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture.open_picker("a", false, cx);
    fixture.keys("enter b escape", cx);
    assert!(!fixture.holds_keys(cx));
    cx.read(|cx| assert!(fixture.window.read(cx).transient.is_none()));
    fixture.keys("c", cx);
    fixture.answer_query(cx);
    settle(cx);
    assert_eq!(focused_editor(&fixture.window, cx), fixture.editor);
    assert_eq!(fixture.text(cx), "xyzc");
}

#[gpui::test]
fn keys_after_accepting_an_input_wait_for_the_command_in_the_restored_view(
    cx: &mut TestAppContext,
) {
    let fixture = fixture("xyz", cx);
    fixture
        .host
        .update(cx, |host, _| host.hold_clipboard_writes());
    fixture.keys("f6 a enter b c", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.host.read(cx).pending_view_request_count() == 1
    });
    assert!(fixture.holds_keys(cx));
    assert_eq!(fixture.text(cx), "xyz");
    fixture
        .host
        .update(cx, |host, cx| host.release_view_requests(cx));
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "xyzbc");
}

#[gpui::test]
fn the_timeout_releases_keys_held_after_accepting_an_input(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture
        .host
        .update(cx, |host, _| host.hold_clipboard_writes());
    fixture.keys("f6 a enter b", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.host.read(cx).pending_view_request_count() == 1
    });
    assert!(fixture.holds_keys(cx));
    advance(cx, super::super::key_hold::KEY_HOLD_TIMEOUT);
    assert!(!fixture.holds_keys(cx));
    assert_eq!(fixture.text(cx), "xyzb");
    fixture
        .host
        .update(cx, |host, cx| host.release_view_requests(cx));
    settle(cx);
}

#[gpui::test]
fn keys_after_a_palette_command_apply_after_it(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture
        .host
        .update(cx, |host, _| host.hold_clipboard_writes());
    fixture.run_from_palette("hold.home", cx);
    fixture.keys("a", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.host.read(cx).pending_view_request_count() == 1
    });
    assert!(fixture.holds_keys(cx));
    assert_eq!(fixture.text(cx), "xyz");
    fixture
        .host
        .update(cx, |host, cx| host.release_view_requests(cx));
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "axyz");
}

#[gpui::test]
fn keys_after_a_palette_command_reach_the_input_it_opens(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture.run_from_palette("hold.ask", cx);
    fixture.keys("a b enter", cx);
    wait_for_clipboard_text("ab", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "xyz");
}

#[gpui::test]
fn keys_and_text_after_an_extension_command_apply_after_it_in_order(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    // The second f8 is itself held, and holds what follows it in turn.
    fixture.keys("f8 a f8 b", cx);
    fixture.input("c", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "bcaxyz");
}

#[gpui::test]
fn a_held_key_resolves_in_the_context_the_command_set(cx: &mut TestAppContext) {
    let fixture = fixture("abc", cx);
    fixture.keys("f7 h", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "abc");
    cx.read(|cx| {
        assert_eq!(
            fixture.editor.read(cx).editor().read(cx).selection(cx),
            (2, 2)
        )
    });
}

#[gpui::test]
fn native_commands_do_not_hold_keys(cx: &mut TestAppContext) {
    let fixture = fixture("abc", cx);
    fixture.keys("home", cx);
    assert!(!fixture.holds_keys(cx));
    cx.read(|cx| {
        assert_eq!(
            fixture.editor.read(cx).editor().read(cx).selection(cx),
            (0, 0)
        )
    });
}

#[gpui::test]
fn the_timeout_releases_keys_while_the_command_still_runs(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture
        .host
        .update(cx, |host, _| host.hold_clipboard_writes());
    fixture.keys("f8 a", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.host.read(cx).pending_view_request_count() == 1
    });
    assert!(fixture.holds_keys(cx));
    assert_eq!(fixture.text(cx), "xyz");
    advance(cx, super::super::key_hold::KEY_HOLD_TIMEOUT);
    assert!(!fixture.holds_keys(cx));
    assert_eq!(fixture.text(cx), "xyza");
    fixture
        .host
        .update(cx, |host, cx| host.release_view_requests(cx));
    settle(cx);
}

#[gpui::test]
fn a_key_after_focus_leaves_the_view_releases_the_held_keys(cx: &mut TestAppContext) {
    use crate::app::commands::dispatch::SPLIT_HORIZONTAL_COMMAND;
    let fixture = fixture("xyz", cx);
    let split = dispatch_product_command(
        &fixture.window,
        fixture.native_window,
        SPLIT_HORIZONTAL_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(split, cx), CommandOutcome::Completed);
    let other = focused_editor(&fixture.window, cx);
    assert_ne!(other, fixture.editor);
    focus_editor(&fixture.editor, 3, &fixture.window, cx);
    fixture
        .host
        .update(cx, |host, _| host.hold_clipboard_writes());
    fixture.keys("f8 a", cx);
    wait_for_api_condition(cx, |cx| {
        fixture.host.read(cx).pending_view_request_count() == 1
    });
    assert_eq!(fixture.text(cx), "xyz");

    // The held key and the new one both go where focus now is.
    focus_editor(&other, 0, &fixture.window, cx);
    fixture.keys("b", cx);
    settle(cx);
    assert!(!fixture.holds_keys(cx));
    assert_eq!(fixture.text(cx), "abxyz");
    fixture
        .host
        .update(cx, |host, cx| host.release_view_requests(cx));
    settle(cx);
}

#[gpui::test]
fn keys_typed_ahead_of_an_input_reach_it(cx: &mut TestAppContext) {
    let fixture = fixture("xyz", cx);
    fixture.keys("f6 a b enter", cx);
    wait_for_api_condition(cx, |cx| cx.read_from_clipboard().is_some());
    assert_eq!(fixture.text(cx), "xyz");
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "ab"
    );
}

/// An input's history rows head its completion list, and choosing one with the
/// completion keys fills the field.
#[gpui::test]
fn an_input_recalls_history_through_the_extension_api(cx: &mut TestAppContext) {
    let fixture = fixture("", cx);
    fixture.keys("f5 f", cx);
    fixture.settle(cx);
    fixture.keys("tab", cx);
    fixture.settle(cx);
    fixture.keys("enter", cx);
    wait_for_api_condition(cx, |cx| cx.read_from_clipboard().is_some());
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "foo bar|null"
    );
}

/// A bar field's history, validated by the host, answers Up and Down.
#[gpui::test]
fn a_bar_field_recalls_history_through_the_extension_api(cx: &mut TestAppContext) {
    let fixture = fixture("", cx);
    fixture.keys("f4", cx);
    fixture.settle(cx);
    fixture.keys("o up up", cx);
    let text = cx.read(|cx| {
        let editor = fixture.editor.read(cx).editor().clone();
        let field = knot_model::editor::bars::BarFieldRef::new(KEY, "recall", "query");
        editor
            .read(cx)
            .bar_input(&field)
            .unwrap()
            .read(cx)
            .text()
            .to_owned()
    });
    assert_eq!(text, "old");
}

/// Named keys and text held behind a text-bound command replay in the order
/// they were pressed, once the command has left the context that claimed them.
#[gpui::test]
fn held_keys_and_text_after_a_text_command_replay_in_order(cx: &mut TestAppContext) {
    let fixture = fixture("", cx);
    fixture.keys("f7", cx);
    fixture.settle(cx);
    fixture.input("ix", cx);
    fixture.keys("enter", cx);
    fixture.input("y", cx);
    fixture.keys("backspace", cx);
    fixture.input("z", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "x\nz");
}

#[gpui::test]
fn a_text_binding_receives_typed_and_composed_text_in_order(cx: &mut TestAppContext) {
    let fixture = windowed_fixture("abc", cx);
    let typed = |cx: &mut TestAppContext| {
        let report =
            dispatch_product_command(&fixture.window, fixture.native_window, "hold.report", cx);
        assert_eq!(wait_for_command(report, cx), CommandOutcome::Completed);
        cx.read(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
            .unwrap_or_default()
    };
    // Without the context nothing claims the text.
    fixture.keys("x", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "abcx");

    fixture.keys("f7 a b", cx);
    fixture.input("c", cx);
    // A key bound in the context still wins over the text binding.
    fixture.keys("h", cx);
    fixture.input("e", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "abcx");
    cx.read(|cx| {
        assert_eq!(
            fixture.editor.read(cx).editor().read(cx).selection(cx),
            (3, 3)
        )
    });
    assert_eq!(typed(cx), "a,b,c,e");

    // The preedit is not shown; the commit arrives as text.
    cx.update_window(fixture.native_window.unwrap(), |_, native_window, cx| {
        fixture.editor.update(cx, |editor, cx| {
            editor.replace_and_mark_text_in_range(None, "k", None, native_window, cx);
            assert_eq!(editor.marked_text_range(native_window, cx), None);
            editor.replace_text_in_range(None, "か", native_window, cx);
        })
    })
    .unwrap();
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "abcx");
    assert_eq!(typed(cx), "a,b,c,e,か");

    // Teardown restores typing.
    fixture
        .host
        .update(cx, |host, cx| host.unload(KEY, cx).unwrap());
    fixture.keys("z", cx);
    fixture.settle(cx);
    assert_eq!(fixture.text(cx), "abczx");
}
