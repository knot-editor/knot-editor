//! The contracts Knot defines and asks itself: every package serving
//! `completion` contributes, and the latest one serving a language's paste
//! contract answers a paste.

use crate::test_support::settle;

use super::extension_restart::{Fixture, start_allowing_failures};
use super::*;

const COMPLETION_FIRST: &str = r#"
import { completionContract } from "knot";
await completionContract.serve({
  provideCompletions() { return { items: [{ label: "first", insertText: "first" }] }; },
});
"#;

const COMPLETION_SECOND: &str = r#"
import { completionContract } from "knot";
await completionContract.serve({
  provideCompletions() { return { items: [{ label: "second", insertText: "second" }] }; },
});
"#;

const COMPLETION_MALFORMED: &str = r#"
import { completionContract } from "knot";
await completionContract.serve({
  provideCompletions() { return { items: [{ label: "fine", insertText: "fine" }, { label: 7, insertText: "bad" }] }; },
});
"#;

#[gpui::test]
fn every_completion_provider_contributes_not_only_the_latest(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(
        &[
            ("@example/first", &[], COMPLETION_FIRST),
            ("@example/second", &["@example/first"], COMPLETION_SECOND),
        ],
        cx,
    );
    let execution = fixture.command(
        super::super::super::commands::dispatch::SHOW_COMPLETIONS_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    let editor = fixture.editor(cx);
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| {
            editor
                .read(cx)
                .completion_state()
                .is_some_and(|(_, pending, _, _)| pending == 0)
        })
    });
    let items = cx.read(|cx| {
        editor
            .read(cx)
            .completion_surface()
            .unwrap()
            .snapshot()
            .items
            .iter()
            .map(|item| (item.label.clone(), item.provider_label.clone()))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        items,
        vec![
            ("first".to_owned(), "@example/first".to_owned()),
            ("second".to_owned(), "@example/second".to_owned()),
        ]
    );
}

#[gpui::test]
fn a_malformed_completion_fails_only_its_own_provider(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(
        &[
            ("@example/first", &[], COMPLETION_FIRST),
            (
                "@example/malformed",
                &["@example/first"],
                COMPLETION_MALFORMED,
            ),
        ],
        cx,
    );
    let execution = fixture.command(
        super::super::super::commands::dispatch::SHOW_COMPLETIONS_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    let editor = fixture.editor(cx);
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| {
            editor
                .read(cx)
                .completion_state()
                .is_some_and(|(_, pending, _, _)| pending == 0)
        })
    });
    let (items, failures) = cx.read(|cx| {
        let snapshot = editor.read(cx).completion_surface().unwrap().snapshot();
        (
            snapshot
                .items
                .iter()
                .map(|item| item.label.clone())
                .collect::<Vec<_>>(),
            snapshot
                .failures
                .iter()
                .map(|failure| (failure.provider_label.clone(), failure.message.clone()))
                .collect::<Vec<_>>(),
        )
    });
    assert_eq!(items, vec!["first".to_owned()]);
    assert_eq!(
        failures,
        vec![(
            "@example/malformed".to_owned(),
            "knot completion: provideCompletions: result.items[1].label: expected string, found number 7 (the provider's schema)".to_owned()
        )]
    );
}

const COMPLETION_WORDS: &str = r#"
import { completionContract } from "knot";
await completionContract.serve({
  provideCompletions() {
    return { items: ["foobar", "football", "bar"].map((word) => ({ label: word, insertText: word })) };
  },
});
"#;

/// Open the completion list with its key and wait for its items.
fn show_completions_by_key(fixture: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    press_keys(fixture.window(), "ctrl-space", cx);
    let editor = fixture.editor(cx);
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| {
            editor
                .read(cx)
                .completion_state()
                .is_some_and(|(_, pending, _, _)| pending == 0)
        })
    });
    cx.read(|cx| {
        editor
            .read(cx)
            .completion_surface()
            .unwrap()
            .snapshot()
            .items
            .iter()
            .map(|item| item.label.clone())
            .collect()
    })
}

#[gpui::test]
fn the_completion_list_follows_typing_and_accepts_with_its_keys(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(&[("@example/words", &[], COMPLETION_WORDS)], cx);
    let window = fixture.window().clone();
    let editor = fixture.editor(cx);
    let text = |cx: &mut TestAppContext| cx.read(|cx| editor.read(cx).model().read(cx).text());

    cx.update(super::super::bind_product_keys);
    type_text(&window, "fo", cx);
    assert_eq!(
        show_completions_by_key(&fixture, cx),
        ["foobar", "football"]
    );
    crate::app::web_view::assert_overlay(fixture.native_window(), "completion-list", cx);
    type_text(&window, "ot", cx);
    let listed = cx.read(|cx| {
        editor
            .read(cx)
            .completion_surface()
            .unwrap()
            .snapshot()
            .items[0]
            .label
            .clone()
    });
    assert_eq!(listed, "football");
    press_keys(&window, "enter", cx);
    assert_eq!(text(cx), "football");

    // Tab replaces the rest of the word too; Down moves the selection.
    press_keys(&window, "enter", cx);
    type_text(&window, "foxyz", cx);
    press_keys(&window, "left left left", cx);
    show_completions_by_key(&fixture, cx);
    press_keys(&window, "down tab", cx);
    assert_eq!(text(cx), "football\nfootball");

    // Escape closes the list, and Enter types a newline again.
    press_keys(&window, "enter", cx);
    type_text(&window, "fo", cx);
    show_completions_by_key(&fixture, cx);
    press_keys(&window, "escape", cx);
    cx.read(|cx| assert!(editor.read(cx).completion_surface().is_none()));
    press_keys(&window, "enter", cx);
    assert_eq!(text(cx), "football\nfootball\nfo\n");
}

/// An incomplete provider whose answer depends on the prefix, and whose
/// answer for "fo" never comes until a newer request supersedes it.
const COMPLETION_INCOMPLETE: &str = r#"
import { completionContract } from "knot";
const aborted = [];
await completionContract.serve({
  async provideCompletions(request, context) {
    if (request.prefix === "fo") {
      context.signal.addEventListener("abort", () => aborted.push(request.prefix));
      return new Promise(() => {});
    }
    // The abort of the superseded call arrives while this one is working.
    if (request.prefix === "fox") await new Promise((resolve) => setTimeout(resolve, 200));
    const tag = `${request.trigger.kind}:${request.languageId}:${aborted.join("+")}`;
    return {
      items: [
        { label: `${request.prefix}-${tag}`, insertText: "first", kind: "function", detail: "fn" },
        { label: `${request.prefix}-second`, insertText: "second", filterText: request.prefix },
      ],
      incomplete: true,
    };
  },
});
"#;

#[gpui::test]
fn an_incomplete_provider_is_asked_again_as_the_word_grows_and_its_stale_call_aborts(
    cx: &mut TestAppContext,
) {
    let fixture =
        start_allowing_failures(&[("@example/incomplete", &[], COMPLETION_INCOMPLETE)], cx);
    let window = fixture.window().clone();
    let editor = fixture.editor(cx);
    cx.update(super::super::bind_product_keys);
    let listed = |cx: &mut TestAppContext| -> Vec<(String, Option<String>)> {
        cx.read(|cx| {
            editor
                .read(cx)
                .completion_surface()
                .map_or_else(Vec::new, |surface| {
                    surface
                        .snapshot()
                        .items
                        .iter()
                        .map(|item| (item.label.clone(), item.detail.clone()))
                        .collect()
                })
        })
    };
    let settled = |cx: &mut TestAppContext| {
        crate::test_support::wait_until(cx, |cx| {
            cx.read(|cx| {
                editor
                    .read(cx)
                    .completion_state()
                    .is_some_and(|(_, pending, _, _)| pending == 0)
            })
        })
    };

    type_text(&window, "f", cx);
    press_keys(&window, "ctrl-space", cx);
    settled(cx);
    assert_eq!(
        listed(cx),
        [
            // An exact match on its filter text outranks a prefix match.
            ("f-second".to_owned(), None),
            ("f-invoked:null:".to_owned(), Some("fn".to_owned())),
        ]
    );

    // "fo" is asked and never answers; the list waits with the session open.
    // The provider must have started the call, or the next keystroke drops it
    // before it runs and its signal never exists to abort.
    type_text(&window, "o", cx);
    settle(cx);
    cx.read(|cx| {
        let (_, pending, _, _) = editor.read(cx).completion_state().unwrap();
        assert_eq!(pending, 1);
    });
    // The next keystroke asks again, which aborts the unanswered call; the
    // new call waits on a timer, so the abort reaches the provider first.
    type_text(&window, "x", cx);
    crate::test_support::advance(cx, std::time::Duration::from_millis(250));
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| {
            editor
                .read(cx)
                .completion_state()
                .is_some_and(|(_, pending, _, _)| pending == 0)
        })
    });
    assert_eq!(
        listed(cx),
        [
            ("fox-second".to_owned(), None),
            ("fox-invoked:null:fo".to_owned(), Some("fn".to_owned())),
        ]
    );
    press_keys(&window, "enter", cx);
    cx.read(|cx| assert_eq!(editor.read(cx).model().read(cx).text(), "second"));
}

/// One provider that declares `.` and answers with the trigger it saw, and
/// one that declares nothing.
const COMPLETION_TRIGGERS: &str = r#"
import { completionContract } from "knot";
await completionContract.serve({
  provideCompletions(request) {
    const trigger = request.trigger.kind + (request.trigger.character ?? "");
    return { items: [{ label: `${request.prefix}.dot-${trigger}`, insertText: `${request.prefix}.dot-${trigger}` }] };
  },
}, { triggerCharacters: ["."] });
await completionContract.serve({
  provideCompletions(request) {
    return { items: [{ label: `${request.prefix}.any-${request.trigger.kind}`, insertText: `${request.prefix}.any-${request.trigger.kind}` }] };
  },
});
"#;

fn listed_labels(
    editor: &Entity<crate::app::editor::Editor>,
    cx: &mut TestAppContext,
) -> Vec<String> {
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| {
            editor
                .read(cx)
                .completion_state()
                .is_some_and(|(_, pending, _, _)| pending == 0)
        })
    });
    cx.read(|cx| {
        editor
            .read(cx)
            .completion_surface()
            .map_or_else(Vec::new, |surface| {
                surface
                    .snapshot()
                    .items
                    .iter()
                    .map(|item| item.label.clone())
                    .collect()
            })
    })
}

fn set_completion_setting(key: &str, value: serde_json::Value, cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.default_global::<crate::app::settings::ApplicationSettings>()
            .0
            .set(key, value, Default::default())
            .unwrap();
    });
}

#[gpui::test]
fn typing_a_word_opens_the_list_after_the_delay_and_more_typing_restarts_it(
    cx: &mut TestAppContext,
) {
    let fixture = start_allowing_failures(&[("@example/triggers", &[], COMPLETION_TRIGGERS)], cx);
    let window = fixture.window().clone();
    let editor = fixture.editor(cx);
    cx.update(super::super::bind_product_keys);
    let open =
        |cx: &mut TestAppContext| cx.read(|cx| editor.read(cx).completion_surface().is_some());
    let wait = |millis, cx: &mut TestAppContext| {
        crate::test_support::advance(cx, std::time::Duration::from_millis(millis));
    };

    type_text(&window, "a", cx);
    wait(20, cx);
    assert!(!open(cx));
    // Typing again within the delay restarts it.
    type_text(&window, "b", cx);
    wait(20, cx);
    assert!(!open(cx));
    wait(15, cx);
    assert_eq!(
        listed_labels(&editor, cx),
        ["ab.dot-typed", "ab.any-typed"].map(String::from)
    );

    // Deleting opens nothing.
    press_keys(&window, "escape", cx);
    set_completion_setting(
        crate::app::settings::COMPLETION_DELAY,
        serde_json::json!(100),
        cx,
    );
    // The dismissed word opens nothing more; the next one does.
    type_text(&window, "c", cx);
    wait(150, cx);
    assert!(!open(cx));
    type_text(&window, " c", cx);
    wait(50, cx);
    assert!(!open(cx));
    wait(60, cx);
    assert!(open(cx));
    press_keys(&window, "escape", cx);
    press_keys(&window, "backspace", cx);
    wait(200, cx);
    assert!(!open(cx));
}

#[gpui::test]
fn completion_auto_off_keeps_typing_from_opening_the_list(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(&[("@example/triggers", &[], COMPLETION_TRIGGERS)], cx);
    let window = fixture.window().clone();
    let editor = fixture.editor(cx);
    set_completion_setting(
        crate::app::settings::COMPLETION_AUTO,
        serde_json::json!(false),
        cx,
    );
    type_text(&window, "ab", cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    settle(cx);
    cx.read(|cx| assert!(editor.read(cx).completion_surface().is_none()));
    // A trigger character still opens it.
    type_text(&window, ".", cx);
    assert_eq!(
        listed_labels(&editor, cx),
        [".dot-character."].map(String::from)
    );
}

#[gpui::test]
fn a_trigger_character_opens_the_list_at_once_for_its_declaring_provider_only(
    cx: &mut TestAppContext,
) {
    let fixture = start_allowing_failures(&[("@example/triggers", &[], COMPLETION_TRIGGERS)], cx);
    let window = fixture.window().clone();
    let editor = fixture.editor(cx);
    type_text(&window, "a.", cx);
    // No clock advance: the character opens it without the delay.
    assert_eq!(
        listed_labels(&editor, cx),
        [".dot-character."].map(String::from)
    );
}

#[gpui::test]
fn a_trigger_character_typed_through_the_platform_input_opens_the_list(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(&[("@example/triggers", &[], COMPLETION_TRIGGERS)], cx);
    let editor = fixture.editor(cx);
    // The platform input handler runs inside the editor view's own update.
    cx.simulate_input(fixture.native_window(), "a.");
    assert_eq!(
        listed_labels(&editor, cx),
        [".dot-character."].map(String::from)
    );
}

const PASTE_PROVIDER: &str = r#"
import { languages, pasteContract } from "knot";
await languages.register({
  id: "rust",
  name: "Rust",
  grammar: "rust",
  queries: { highlights: "(string_literal) @string" },
});
await pasteContract("rust").serve({
  providePaste({ text, selectedText }) {
    if (text === "boom") throw new Error("paste provider broke");
    if (text === "number") return 7;
    return text === "keep" ? null : `<${selectedText}|${text}>`;
  },
});
"#;

/// Paste `clipboard` over the middle two characters of `xaby` in `language`,
/// returning the text it leaves.
fn paste_over_selection(
    fixture: &Fixture,
    language: Option<&str>,
    clipboard: &str,
    cx: &mut TestAppContext,
) -> String {
    let editor = fixture.editor(cx);
    let model = cx.read(|cx| editor.read(cx).model().clone());
    cx.update(|cx| {
        model.update(cx, |model, _| model.reset_to_text("xaby"));
        crate::app::languages::set_document_language(&model, None, language.map(str::to_owned), cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(clipboard.into()));
    });
    settle(cx);
    editor.update(cx, |editor, cx| {
        editor.set_selection(1, 3, crate::app::editor::Reveal::Nearest, cx)
    });
    let execution = fixture.command(super::super::PASTE_COMMAND, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| model.read(cx).text())
}

#[gpui::test]
fn paste_uses_the_answer_of_the_languages_provider(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(&[("@example/paste", &[], PASTE_PROVIDER)], cx);
    let rust = Some("rust");
    assert_eq!(
        paste_over_selection(&fixture, rust, "url", cx),
        "x<ab|url>y"
    );
    // A null answer or a throw pastes the clipboard's text.
    assert_eq!(paste_over_selection(&fixture, rust, "keep", cx), "xkeepy");
    assert_eq!(paste_over_selection(&fixture, rust, "boom", cx), "xboomy");
    // An answer the contract does not allow pastes the clipboard's text too.
    assert_eq!(
        paste_over_selection(&fixture, rust, "number", cx),
        "xnumbery"
    );
    // A language without a provider pastes the text as is.
    assert_eq!(paste_over_selection(&fixture, None, "url", cx), "xurly");
}

const PREPARE_PASTE: &str = r#"
import { commands, workbench } from "knot";
await commands.register("prepare.paste", async ({ editor }) => {
  const result = {
    selection: await editor.preparePaste("url"),
    keep: await editor.preparePaste("keep"),
    boom: await editor.preparePaste("boom"),
    range: await editor.preparePaste("url", [0, 1]),
  };
  try { await editor.preparePaste("url", [0, 9]); } catch (error) { result.invalid = error.code; }
  await workbench.writeClipboardText(JSON.stringify(result));
});
"#;

#[gpui::test]
fn prepare_paste_answers_without_editing(cx: &mut TestAppContext) {
    let fixture = start_allowing_failures(
        &[
            ("@example/paste", &[], PASTE_PROVIDER),
            ("@example/prepare", &[], PREPARE_PASTE),
        ],
        cx,
    );
    let editor = fixture.editor(cx);
    let model = cx.read(|cx| editor.read(cx).model().clone());
    cx.update(|cx| {
        model.update(cx, |model, _| model.reset_to_text("xaby"));
        crate::app::languages::set_document_language(&model, None, Some("rust".into()), cx);
    });
    settle(cx);
    editor.update(cx, |editor, cx| {
        editor.set_selection(1, 3, crate::app::editor::Reveal::Nearest, cx)
    });
    let answer: serde_json::Value =
        serde_json::from_str(&fixture.clipboard_after("prepare.paste", cx)).unwrap();
    assert_eq!(
        answer,
        serde_json::json!({
            "selection": "<ab|url>",
            "keep": "keep",
            "boom": "boom",
            "range": "<x|url>",
            "invalid": "InvalidRange",
        })
    );
    assert_eq!(cx.read(|cx| model.read(cx).text()), "xaby");

    // Without a provider for the language, the text comes back as is.
    cx.update(|cx| crate::app::languages::set_document_language(&model, None, None, cx));
    settle(cx);
    let answer: serde_json::Value =
        serde_json::from_str(&fixture.clipboard_after("prepare.paste", cx)).unwrap();
    assert_eq!(answer["selection"], "url");
}
