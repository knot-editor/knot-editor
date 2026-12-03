//! `documents.symbols` and `documents.onDidChangeSymbols` through registered
//! extension commands.
use super::*;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r##"
import { commands, documents, languages, workbench } from "knot";
await languages.register({
  id: "rust", name: "Rust", grammar: "rust", fileExtensions: ["rs"],
  queries: {
    highlights: "(identifier) @variable",
    symbols: "(function_item name: (identifier) @name) @definition.function",
  },
});
await languages.register({
  id: "python", name: "Python", grammar: "python", fileExtensions: ["py"],
  queries: {
    highlights: "(identifier) @variable",
    symbols: "(function_definition name: (identifier) @name) @definition.function",
  },
});
let id;
let subscription;
const log = [];
const publish = (text) => workbench.writeClipboardText(text);
await commands.register("sym.attach", async ({ buffer }) => {
  id = (await documents.list()).find((candidate) => candidate.buffer === buffer).id;
  subscription = await documents.onDidChangeSymbols(id, async () => {
    const { revision, symbols } = await documents.symbols(id);
    log.push(`${revision}:${symbols.map((symbol) => symbol.name).join(",")}`);
    await publish(log.join("|"));
  });
});
await commands.register("sym.language", async ({ arguments: language }) => {
  await documents.setLanguage(id, language);
});
await commands.register("sym.read", async () => {
  const result = await documents.symbols(id);
  if (!Object.isFrozen(result) || !Object.isFrozen(result.symbols)) throw new Error("not frozen");
  await publish(JSON.stringify(result));
});
await commands.register("sym.detach", async () => {
  await subscription[Symbol.asyncDispose]();
});
await commands.register("sym.unknown", async () => {
  try {
    await documents.symbols("00000000-0000-0000-0000-000000000000");
  } catch (error) {
    await publish(error.code);
  }
});
"##;

fn clipboard_text(cx: &gpui::App) -> Option<String> {
    cx.read_from_clipboard()?.text()
}

#[gpui::test]
fn document_symbols_read_nested_and_notify_after_edits_and_language_changes(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| {
        model
            .replace(0..0, "fn a() {\n    fn inner() {}\n}\n")
            .unwrap()
    });
    let (window, native_window) = product_window(document, model.clone(), cx);
    let key = ExtensionKey::new(ExtensionId::new(960), ExtensionLifecycleId::new(1));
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
    let run = |name: &'static str, arguments: CommandArgumentValue, cx: &mut TestAppContext| {
        let execution = dispatch_product_command_with(&window, native_window, name, arguments, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("sym.attach", CommandArgumentValue::Null, cx);
    assert_eq!(
        cx.read(super::super::super::extensions::host::symbol_watch_count),
        1
    );

    // Plain text has no symbols; an explicit language starts the syntax and
    // notifies once its tree is current.
    run("sym.read", CommandArgumentValue::Null, cx);
    let read: serde_json::Value = serde_json::from_str(&cx.read(clipboard_text).unwrap()).unwrap();
    assert_eq!(read["symbols"], serde_json::json!([]));
    run(
        "sym.language",
        CommandArgumentValue::String("rust".into()),
        cx,
    );
    settle(cx);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(":a"))
    });
    run("sym.read", CommandArgumentValue::Null, cx);
    let read: serde_json::Value = serde_json::from_str(&cx.read(clipboard_text).unwrap()).unwrap();
    assert_eq!(
        read["revision"].as_u64(),
        Some(model.read_with(cx, |model, _| model.revision()))
    );
    let symbol = &read["symbols"][0];
    assert_eq!(symbol["name"], "a");
    assert_eq!(symbol["kind"], "function");
    assert_eq!(symbol["range"]["startByteOffset"], 0);
    assert_eq!(symbol["nameRange"]["startByteOffset"], 3);
    assert_eq!(symbol["children"][0]["name"], "inner");
    assert_eq!(symbol["children"][0]["children"], serde_json::json!([]));

    // An edit notifies, and a later language change does too.
    model.update(cx, |model, cx| {
        let end = model.len();
        model.replace(end..end, "fn b() {}\n").unwrap();
        cx.notify();
    });
    settle(cx);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(":a,b"))
    });
    run(
        "sym.language",
        CommandArgumentValue::String("python".into()),
        cx,
    );
    settle(cx);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(":"))
    });

    run("sym.unknown", CommandArgumentValue::Null, cx);
    assert_eq!(cx.read(clipboard_text).as_deref(), Some("DocumentNotFound"));

    // Disposing ends the watch, and teardown releases one still held.
    run("sym.detach", CommandArgumentValue::Null, cx);
    settle(cx);
    assert_eq!(
        cx.read(super::super::super::extensions::host::symbol_watch_count),
        0
    );
    run("sym.attach", CommandArgumentValue::Null, cx);
    assert_eq!(
        cx.read(super::super::super::extensions::host::symbol_watch_count),
        1
    );
    host.update(cx, |host, cx| host.unload(key, cx)).unwrap();
    settle(cx);
    assert_eq!(
        cx.read(super::super::super::extensions::host::symbol_watch_count),
        0
    );
}
