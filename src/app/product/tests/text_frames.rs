//! Contributed text frames: the editor gutter and the end they follow when they opt in.

use crate::test_support::settle;

use super::*;
use crate::app::workbench::ExtensionView;
use knot_protocol::ExtensionKey;

const SOURCE: &str = r#"
import { workbench } from "knot";
const plain = await workbench.registerView({
  id: "frame.plain", title: "Plain", content: { kind: "text" },
  placement: { location: "bottomLeft" },
});
const numbered = await workbench.registerView({
  id: "frame.numbered", title: "Numbered", content: { kind: "text" }, gutter: true,
  placement: { location: "bottomRight" },
});
await plain.setText("one\ntwo\n");
await numbered.setText("one\ntwo\n");
for (const [contribution, message] of [
  [{ id: "frame.tree", title: "Tree", content: { kind: "tree", provider: { getChildren: async () => [] } }, gutter: true },
   "view gutter applies only to text content"],
  [{ id: "frame.bad", title: "Bad", content: { kind: "text" }, gutter: "yes" },
   "view gutter must be a boolean"],
]) {
  try {
    await workbench.registerView(contribution);
    throw new Error(`accepted ${contribution.id}`);
  } catch (error) {
    if (!(error instanceof TypeError) || error.message !== message) throw error;
  }
}
"#;

const FOLLOW: &str = r#"
import { workbench } from "knot";
const log = await workbench.registerView({
  id: "frame.log", title: "Log", content: { kind: "text" }, follow: true,
  placement: { location: "bottomLeft" },
});
await log.setText(Array.from({ length: 300 }, (_, line) => `line ${line}\n`).join(""));
try {
  await workbench.registerView({ id: "frame.bad", title: "Bad", content: { kind: "text" }, follow: 1 });
  throw new Error("accepted follow: 1");
} catch (error) {
  if (!(error instanceof TypeError) || error.message !== "view follow must be a boolean") throw error;
}
"#;

#[gpui::test]
fn text_frames_that_follow_show_the_end_of_new_text(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, _) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(971), ExtensionLifecycleId::new(1));
    let loaded = Arc::new(Mutex::new(None));
    let result = loaded.clone();
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, FOLLOW).unwrap();
        cx.spawn(async move |_, _| {
            *result.lock().unwrap() = Some(execution.await.map(|_| ()));
        })
        .detach();
    });
    wait_for_api_condition(cx, |_| loaded.lock().unwrap().is_some());
    loaded.lock().unwrap().take().unwrap().unwrap();
    cx.refresh().unwrap();
    settle(cx);

    cx.read(
        |cx| match &window.read(cx).contributed_views["frame.log"].content {
            ExtensionView::Text(view) => {
                let editor = view.read(cx).editor().read(cx).editor().read(cx);
                assert!(
                    editor.scroll_top() > 200.,
                    "scrolled to {}",
                    editor.scroll_top()
                );
            }
            ExtensionView::Tree(_) | ExtensionView::Layout(..) => {
                panic!("frame.log is a text frame")
            }
        },
    );
}

#[gpui::test]
fn text_frames_show_the_gutter_only_when_registered_with_one(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, _) = product_window(document, model, cx);
    let key = ExtensionKey::new(ExtensionId::new(970), ExtensionLifecycleId::new(1));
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
    cx.refresh().unwrap();
    settle(cx);

    let text_offset = |id: &str, cx: &mut TestAppContext| {
        cx.read(|cx| match &window.read(cx).contributed_views[id].content {
            ExtensionView::Text(view) => {
                let editor = view.read(cx).editor().read(cx);
                let bounds = editor.interaction_bounds();
                assert!(bounds.size.width > px(0.), "{id} was painted");
                editor.text_bounds().origin.x - bounds.origin.x
            }
            ExtensionView::Tree(_) | ExtensionView::Layout(..) => panic!("{id} is a text frame"),
        })
    };
    // Pushed text is what the frame's editor shows.
    cx.read(
        |cx| match &window.read(cx).contributed_views["frame.plain"].content {
            ExtensionView::Text(view) => assert_eq!(view.read(cx).text(cx), "one\ntwo\n"),
            ExtensionView::Tree(_) | ExtensionView::Layout(..) => {
                panic!("frame.plain is a text frame")
            }
        },
    );
    // A frame without a gutter keeps only the small text inset.
    assert!(text_offset("frame.plain", cx) < px(16.));
    assert!(text_offset("frame.numbered", cx) > px(16.));
}
