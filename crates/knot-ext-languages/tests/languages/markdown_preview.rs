//! The Markdown preview beside a real editor.
use gpui::TestAppContext;
use serde_json::json;

use super::bundled::PACKAGES;
use knot::test_support::{TestProduct, TestWindow, settle, wait_until, wait_until_eq};

/// The line of the last scroll message sent to the page.
fn page_line(window: &TestWindow, cx: &mut TestAppContext) -> Option<f64> {
    let messages = window.page_messages(cx);
    let scroll = messages.iter().rfind(|message| message["type"] == "scroll");
    scroll.and_then(|message| message["line"].as_f64())
}

#[gpui::test]
fn the_preview_and_its_editor_follow_each_others_scrolling(cx: &mut TestAppContext) {
    let markdown: Vec<_> = PACKAGES
        .iter()
        .filter(|package| {
            package
                .manifest
                .contains("\"name\": \"@knot/language-markdown\"")
        })
        .copied()
        .collect();
    let product = TestProduct::start(Box::leak(markdown.into_boxed_slice()), cx);
    let editor = product.windowed_editor(&"line\n\n".repeat(100), cx);
    editor.set_language("markdown", cx);
    let window = editor.window(cx);
    window.run_command("markdown.openPreviewToSide", cx);
    wait_until_eq(cx, |cx| page_line(&window, cx), Some(0.));

    editor.scroll_rows(30, cx);
    window.paint(cx);
    wait_until_eq(cx, |cx| page_line(&window, cx), Some(30.));

    // The editor goes where the page scrolled, which is not sent back.
    let sent = window.page_messages(cx).len();
    window.send_from_page(json!({ "type": "scroll", "line": 50 }), cx);
    wait_until(cx, |cx| {
        window.paint(cx);
        editor.viewport(cx).0 == 50
    });
    settle(cx);
    assert_eq!(window.page_messages(cx).len(), sent);

    // The next scroll of the editor is.
    editor.scroll_rows(10, cx);
    window.paint(cx);
    wait_until_eq(cx, |cx| page_line(&window, cx), Some(60.));
    assert_eq!(window.page_messages(cx).len(), sent + 1);
}
