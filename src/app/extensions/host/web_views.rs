//! Web views that packages create.
//!
//! Each belongs to the lifecycle that created it and ends with it or on
//! disposal. Ending a view closes its page's channel, so the package's pending
//! event read finishes, and a layout that still holds it shows it closed.

use std::sync::Arc;

use futures::channel::mpsc::{self, UnboundedReceiver};
use futures::lock::Mutex;
use gpui::{App, AppContext as _, Entity};
use knot_model::resource::ResourceUri;
use knot_protocol::ExtensionKey;

use super::ProductExtensionHost;
use crate::app::web_view::{WebEvent, WebView};

/// The page events of one web view, which its package reads one at a time.
pub(crate) type WebEvents = Arc<Mutex<UnboundedReceiver<WebEvent>>>;

pub(super) struct WebViewState {
    owner: ExtensionKey,
    pub(super) view: Entity<WebView>,
    events: WebEvents,
}

impl ProductExtensionHost {
    pub(crate) fn create_web_view(
        &mut self,
        owner: ExtensionKey,
        html: String,
        roots: Vec<ResourceUri>,
        remote: bool,
        cx: &mut App,
    ) -> u64 {
        let (sender, receiver) = mpsc::unbounded();
        let assets = self.package_assets.get(&owner).cloned().unwrap_or_default();
        let view = cx.new(|cx| WebView::new(html, assets, roots, remote, sender, cx));
        self.next_web_view += 1;
        let id = self.next_web_view;
        self.web_views.insert(
            id,
            WebViewState {
                owner,
                view,
                events: Arc::new(Mutex::new(receiver)),
            },
        );
        id
    }

    /// The web view `id` names, when `owner` created it and has not ended it.
    pub(crate) fn owned_web_view(&self, owner: ExtensionKey, id: u64) -> Option<Entity<WebView>> {
        self.web_views
            .get(&id)
            .filter(|state| state.owner == owner)
            .map(|state| state.view.clone())
    }

    /// The page events of the web view `id`, when `owner` owns it.
    pub(crate) fn web_view_events(&self, owner: ExtensionKey, id: u64) -> Option<WebEvents> {
        self.web_views
            .get(&id)
            .filter(|state| state.owner == owner)
            .map(|state| state.events.clone())
    }

    /// End a web view `owner` owns; whether it did.
    pub(crate) fn dispose_web_view(&mut self, owner: ExtensionKey, id: u64, cx: &mut App) -> bool {
        if self.owned_web_view(owner, id).is_none() {
            return false;
        }
        self.release_web_view(id, cx);
        true
    }

    fn release_web_view(&mut self, id: u64, cx: &mut App) {
        if let Some(state) = self.web_views.remove(&id) {
            state.view.update(cx, |view, cx| view.close(cx));
        }
    }

    /// End every web view one lifecycle created.
    pub(super) fn release_web_views_of(&mut self, key: ExtensionKey, cx: &mut App) {
        let owned = self
            .web_views
            .iter()
            .filter(|(_, state)| state.owner == key)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in owned {
            self.release_web_view(id, cx);
        }
    }
}
