//! `documents.textObjects` and `documents.textObjectNeighbors` through
//! registered extension commands.
use super::*;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r##"
import { commands, documents, languages, workbench } from "knot";
await languages.register({
  id: "rust", name: "Rust", grammar: "rust", fileExtensions: ["rs"],
  queries: {
    highlights: "(identifier) @variable",
    textobjects: "(function_item body: (block . \"{\" . (_) @function.inner (_)? @function.inner . \"}\")) @function.outer",
  },
});
await languages.register({
  id: "python", name: "Python", grammar: "python", fileExtensions: ["py"],
  queries: { highlights: "(identifier) @variable" },
});
let id;
const publish = (text) => workbench.writeClipboardText(text);
await commands.register("to.attach", async ({ buffer }) => {
  id = (await documents.list()).find((candidate) => candidate.buffer === buffer).id;
});
await commands.register("to.language", async ({ arguments: language }) => {
  await documents.setLanguage(id, language);
});
await commands.register("to.read", async ({ arguments: offset }) => {
  const result = await documents.textObjects(id, { startByteOffset: offset, endByteOffset: offset }, "function");
  if (!Object.isFrozen(result) || !Object.isFrozen(result.matches)) throw new Error("not frozen");
  await publish(JSON.stringify(result));
});
await commands.register("to.neighbors", async ({ arguments: offset }) => {
  await publish(JSON.stringify(await documents.textObjectNeighbors(id, offset, "function")));
});
await commands.register("to.unknown", async () => {
  try {
    await documents.textObjects("00000000-0000-0000-0000-000000000000",
      { startByteOffset: 0, endByteOffset: 0 }, "function");
  } catch (error) {
    await publish(error.code);
  }
  try {
    await documents.textObjects(id, { startByteOffset: 0, endByteOffset: 0 }, "loop");
  } catch (error) {
    await publish(`${error.name}`);
  }
});
"##;

fn clipboard_text(cx: &gpui::App) -> Option<String> {
    cx.read_from_clipboard()?.text()
}

#[gpui::test]
fn text_objects_wait_for_the_tree_and_report_languages_without_a_query(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| {
        model.replace(0..0, "fn a() {\n    1;\n}\n").unwrap()
    });
    let (window, native_window) = product_window(document, model.clone(), cx);
    let key = ExtensionKey::new(ExtensionId::new(961), ExtensionLifecycleId::new(1));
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
    run("to.attach", CommandArgumentValue::Null, cx);
    let read = |cx: &mut TestAppContext| -> serde_json::Value {
        serde_json::from_str(&cx.read(clipboard_text).unwrap()).unwrap()
    };

    // Plain text has no syntax, so the object is undefined.
    run("to.read", CommandArgumentValue::Number(5.0), cx);
    let result = read(cx);
    assert_eq!(result["defined"], false);
    assert_eq!(result["matches"], serde_json::json!([]));

    run(
        "to.language",
        CommandArgumentValue::String("rust".into()),
        cx,
    );
    run("to.read", CommandArgumentValue::Number(12.0), cx);
    let result = read(cx);
    assert_eq!(result["defined"], true);
    assert_eq!(result["matches"][0]["outer"]["startByteOffset"], 0);
    assert_eq!(result["matches"][0]["outer"]["endByteOffset"], 17);
    assert_eq!(result["matches"][0]["inner"]["startByteOffset"], 13);

    // A read right after an edit sees the edited tree.
    model.update(cx, |model, cx| {
        let end = model.len();
        model.replace(end..end, "fn b() {\n    2;\n}\n").unwrap();
        cx.notify();
    });
    run("to.read", CommandArgumentValue::Number(30.0), cx);
    let result = read(cx);
    assert_eq!(
        result["revision"].as_u64(),
        Some(model.read_with(cx, |model, _| model.revision()))
    );
    assert_eq!(result["matches"][0]["outer"]["startByteOffset"], 18);
    run("to.neighbors", CommandArgumentValue::Number(30.0), cx);
    let result = read(cx);
    assert_eq!(result["previousStart"], 18);
    assert_eq!(result["nextStart"], serde_json::Value::Null);
    assert_eq!(result["previousEnd"], 17);

    // A language without a `textobjects` query defines no object.
    run(
        "to.language",
        CommandArgumentValue::String("python".into()),
        cx,
    );
    run("to.read", CommandArgumentValue::Number(12.0), cx);
    let result = read(cx);
    assert_eq!(result["defined"], false);
    assert_eq!(result["matches"], serde_json::json!([]));

    run("to.unknown", CommandArgumentValue::Null, cx);
    assert_eq!(cx.read(clipboard_text).as_deref(), Some("TypeError"));
}
