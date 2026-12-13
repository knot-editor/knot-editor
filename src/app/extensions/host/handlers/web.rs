//! Web views for packages: creating them, their page's HTML and messages, and
//! the events the page sends back.

use futures::StreamExt as _;
use knot_model::extensions::package::Entitlement;

use super::*;
use crate::app::web_view::WebEvent;

/// Failures of the web view operations.
#[derive(Debug, HostError)]
pub(crate) enum WebViewError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "WebViewClosed", message = "WebViewClosed")]
    WebViewClosed,
    #[error(code = "EntitlementNotDeclared", message = "EntitlementNotDeclared")]
    EntitlementNotDeclared,
}

impl From<AccessError> for WebViewError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WebViewHtmlArguments {
    html: String,
    roots: Vec<knot_model::resource::ResourceUri>,
    remote: bool,
}

impl HostArguments for WebViewHtmlArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            html: reader.text(2, "web view html must be text")?,
            roots: reader
                .text_list(3)?
                .iter()
                .map(|root| knot_model::resource::ResourceUri::parse(root))
                .collect::<Result<_, _>>()
                .map_err(|_| DecodeError::Type("web view roots must be resource URIs"))?,
            remote: reader
                .optional_boolean(4, "web view remote must be a boolean")?
                .unwrap_or(false),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WebViewReference {
    view: u64,
}

impl HostArguments for WebViewReference {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            view: reader.integer(2)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WebViewTextArguments {
    view: u64,
    text: String,
}

impl HostArguments for WebViewTextArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            view: reader.integer(2)?,
            text: reader.text(3, "web view text must be text")?,
        })
    }
}

fn caller(context: &HostContext) -> ExtensionKey {
    ExtensionKey::new(context.request.extension, context.request.lifecycle)
}

/// Create a web view showing `html`, owned by the calling lifecycle.
#[host_operation("createWebView")]
async fn create_web_view(
    context: HostContext,
    arguments: WebViewHtmlArguments,
) -> Result<u64, WebViewError> {
    let key = caller(&context);
    context.foreground(|host, cx| {
        if arguments.remote && !host.holds_entitlement(key, Entitlement::Network) {
            return Err(WebViewError::EntitlementNotDeclared);
        }
        Ok(host.create_web_view(key, arguments.html, arguments.roots, arguments.remote, cx))
    })?
}

/// Replace the HTML of a web view the caller owns.
#[host_operation("setWebViewHtml")]
async fn set_web_view_html(
    context: HostContext,
    arguments: WebViewTextArguments,
) -> Result<(), WebViewError> {
    let key = caller(&context);
    context.foreground(|host, cx| {
        let view = host
            .owned_web_view(key, arguments.view)
            .ok_or(WebViewError::WebViewClosed)?;
        view.update(cx, |view, cx| view.set_html(arguments.text, cx));
        Ok(())
    })?
}

/// Send a message, as JSON text, to the page of a web view the caller owns.
#[host_operation("postWebView")]
async fn post_web_view(
    context: HostContext,
    arguments: WebViewTextArguments,
) -> Result<(), WebViewError> {
    let key = caller(&context);
    context.foreground(|host, cx| {
        let view = host
            .owned_web_view(key, arguments.view)
            .ok_or(WebViewError::WebViewClosed)?;
        view.update(cx, |view, _| view.post(arguments.text));
        Ok(())
    })?
}

/// The next event the page of a web view sends, as JSON text, or `None` once
/// the view ended. Events wait in the application until read.
#[host_operation("nextWebViewEvent")]
async fn next_web_view_event(
    context: HostContext,
    arguments: WebViewReference,
) -> Result<Option<String>, WebViewError> {
    let key = caller(&context);
    let Some(events) = context.foreground(|host, _| host.web_view_events(key, arguments.view))?
    else {
        return Ok(None);
    };
    let event = events.lock().await.next().await;
    Ok(event.map(|event| {
        match event {
            WebEvent::Message(data) => serde_json::json!({ "kind": "message", "data": data }),
            WebEvent::Link(url) => serde_json::json!({ "kind": "link", "url": url }),
        }
        .to_string()
    }))
}

/// End a web view the caller owns.
#[host_operation("disposeWebView")]
async fn dispose_web_view(
    context: HostContext,
    arguments: WebViewReference,
) -> Result<(), WebViewError> {
    let key = caller(&context);
    if context.foreground(|host, cx| host.dispose_web_view(key, arguments.view, cx))? {
        Ok(())
    } else {
        Err(WebViewError::WebViewClosed)
    }
}
