//! Web views that packages create: ownership, the page's HTML and messages,
//! its events, and the end of a view.

use crate::app::web_view::{WebEvent, WebView};
use crate::test_support::{settle, wait_until};

use super::storage_tests::{finish, host};
use super::*;
use gpui::TestAppContext;
use knot_protocol::{ExtensionId, ExtensionLifecycleId};

const PACKAGE: &str = "@example/web";

fn key(lifecycle: u64) -> ExtensionKey {
    ExtensionKey::new(
        ExtensionId::new(950 + lifecycle / 10),
        ExtensionLifecycleId::new(lifecycle),
    )
}

fn run(host: &Entity<ProductExtensionHost>, lifecycle: u64, source: &str, cx: &mut TestAppContext) {
    let source = format!("{PRELUDE}\n{source}");
    let execution = host.update(cx, |host, _| {
        host.load_test_source_with_storage(key(lifecycle), &source, PACKAGE)
            .unwrap()
    });
    finish(execution, cx).unwrap();
}

const PRELUDE: &str = r#"
import { web } from 'knot';
const check = (condition, message) => { if (!condition) throw new Error(message); };
const expectCode = async (operation, code) => {
  try { await operation(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
};
"#;

/// The live web views, in creation order.
fn views(host: &Entity<ProductExtensionHost>, cx: &TestAppContext) -> Vec<Entity<WebView>> {
    cx.read(|cx| {
        let mut views: Vec<_> = host.read(cx).web_views.iter().collect();
        views.sort_by_key(|(id, _)| **id);
        views
            .into_iter()
            .map(|(_, state)| state.view.clone())
            .collect()
    })
}

#[gpui::test]
fn a_web_view_takes_html_and_messages_and_hears_the_page(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let host = host(root.path(), cx);
    run(
        &host,
        1,
        r#"
        const view = await web.create({ html: "<p>one</p>" });
        await view.setHtml("<p>two</p>");
        await view.post({ n: 1 });
        view.onMessage((message) => view.post({ echo: message }));
        view.onLink((url) => view.post({ link: url }));
        let rejected = 0;
        for (const options of [undefined, {}, { html: 1 }, { html: "", other: true }, { html: "", roots: "file:///a" }, { html: "", roots: ["not a uri"] }]) {
          try { await web.create(options); } catch (error) { if (error instanceof TypeError) rejected++; }
        }
        check(rejected === 6, "invalid options");
        await web.create({ html: "", roots: ["file:///a", "mem://f/b"] });
        try { await view.post(() => {}); throw new Error("posted a function"); }
        catch (error) { check(error instanceof TypeError, "a message is JSON"); }
        "#,
        cx,
    );
    let [view, _roots] = views(&host, cx).try_into().unwrap();
    cx.read(|cx| {
        assert_eq!(view.read(cx).html(), "<p>two</p>");
        assert_eq!(view.read(cx).posted(), [r#"{"n":1}"#]);
    });
    cx.read(|cx| {
        let view = view.read(cx);
        view.deliver(WebEvent::Message(r#"{"a":[2]}"#.into()));
        view.deliver(WebEvent::Link("https://example.com/".into()));
    });
    wait_until(cx, |cx| cx.read(|cx| view.read(cx).posted().len() == 3));
    cx.read(|cx| {
        assert_eq!(
            view.read(cx).posted()[1..],
            [
                r#"{"echo":{"a":[2]}}"#,
                r#"{"link":"https://example.com/"}"#
            ]
        );
    });
}

#[gpui::test]
fn a_remote_web_view_needs_the_network_entitlement(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let host = host(root.path(), cx);
    run(
        &host,
        1,
        r#"
        await expectCode(() => web.create({ html: "", remote: true }), "EntitlementNotDeclared");
        await web.create({ html: "", remote: false });
        try { await web.create({ html: "", remote: 1 }); throw new Error("accepted"); }
        catch (error) { check(error instanceof TypeError, "remote is a boolean"); }
        "#,
        cx,
    );
    assert_eq!(views(&host, cx).len(), 1);
    host.update(cx, |host, _| {
        host.declared_entitlements.insert(
            key(10),
            vec![knot_model::extensions::package::Entitlement::Network],
        );
    });
    run(
        &host,
        10,
        r#"await web.create({ html: "", remote: true });"#,
        cx,
    );
    assert_eq!(views(&host, cx).len(), 2);
}

#[gpui::test]
fn disposal_and_unload_end_the_web_views_of_a_lifecycle(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let host = host(root.path(), cx);
    run(
        &host,
        1,
        r#"
        const gone = await web.create({ html: "" });
        await gone[Symbol.asyncDispose]();
        await expectCode(() => gone.setHtml("x"), "WebViewClosed");
        await expectCode(() => gone.post(1), "WebViewClosed");
        await web.create({ html: "kept" });
        "#,
        cx,
    );
    run(&host, 10, r#"await web.create({ html: "other" });"#, cx);
    let [kept, other] = views(&host, cx).try_into().unwrap();
    ProductExtensionHost::unload_and_wait(&host, key(1), cx);
    settle(cx);
    cx.read(|cx| {
        assert!(kept.read(cx).is_closed());
        assert!(!other.read(cx).is_closed());
    });
    assert_eq!(views(&host, cx).len(), 1);
    ProductExtensionHost::unload_and_wait(&host, key(10), cx);
    settle(cx);
    assert!(views(&host, cx).is_empty());
}
