//! What lifecycles observe: application changes, buffers, document symbols,
//! and settings.

use super::*;

pub(crate) fn application_changed(cx: &mut App) {
    crate::app::application_observation::changed(cx);
}

/// Publish a window's settled view-state change after committing any pending
/// metadata changes, so the event follows the window's structural events.
pub(crate) fn view_state_changed(window: knot_protocol::WindowTarget, cx: &mut App) {
    if let Some(host) = entity(cx) {
        host.update(cx, |host, cx| {
            host.publish_application_change(
                knot_protocol::ApplicationChange::ViewStateChanged { window },
                cx,
            )
        });
    }
}

/// Publish that a folder trust decision changed.
pub(crate) fn trust_changed(cx: &mut App) {
    if let Some(host) = entity(cx) {
        host.update(cx, |host, cx| {
            host.publish_application_change(knot_protocol::ApplicationChange::TrustChanged, cx)
        });
    }
}

pub(super) struct ApplicationLaunched;

impl Global for ApplicationLaunched {}

/// Record that startup committed its windows; observers see `launched` once.
pub(crate) fn launched(cx: &mut App) {
    cx.set_global(ApplicationLaunched);
    application_changed(cx);
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn reset_launched_for_test(cx: &mut App) {
    if cx.has_global::<ApplicationLaunched>() {
        cx.remove_global::<ApplicationLaunched>();
    }
}

#[cfg(test)]
pub(crate) fn symbol_watch_count(cx: &App) -> usize {
    entity(cx).map_or(0, |host| host.read(cx).symbol_watches.len())
}

#[cfg(test)]
pub(crate) fn setting_observer_count(cx: &App) -> usize {
    entity(cx).map_or(0, |host| host.read(cx).setting_observers.len())
}

/// Follows one document's symbols for one subscription, as `FoldWatch` follows
/// an editor's folds.
pub(super) struct SymbolsWatch {
    pub(super) owner: ExtensionKey,
    pub(super) last: (u64, Option<u64>),
    pub(super) pending: bool,
    pub(super) _observation: Subscription,
}

impl ProductExtensionHost {
    /// Notify `owner` when `buffer`'s symbols may have changed: when its text
    /// or syntax tree moves on and the tree has caught up with the text.
    /// Notifications coalesce until the listener's turn acknowledges one.
    pub(super) fn watch_document_symbols(
        &mut self,
        owner: ExtensionKey,
        buffer: &Entity<crate::app::model::Buffer>,
        cx: &mut Context<Self>,
    ) -> knot_protocol::SymbolsSubscriptionId {
        self.next_symbols_watch += 1;
        let id = knot_protocol::SymbolsSubscriptionId::new(self.next_symbols_watch);
        let last = buffer.read(cx).symbols_version();
        let observation = cx.observe(buffer, move |host, buffer, cx| {
            host.document_symbols_observed(id, &buffer, cx)
        });
        self.symbol_watches.insert(
            id,
            SymbolsWatch {
                owner,
                last,
                pending: false,
                _observation: observation,
            },
        );
        id
    }

    pub(super) fn document_symbols_observed(
        &mut self,
        id: knot_protocol::SymbolsSubscriptionId,
        buffer: &Entity<crate::app::model::Buffer>,
        cx: &App,
    ) {
        let model = buffer.read(cx);
        let Some(watch) = self.symbol_watches.get_mut(&id) else {
            return;
        };
        let version = model.symbols_version();
        if watch.last == version || !model.syntax_is_current() {
            return;
        }
        watch.last = version;
        if !watch.pending {
            watch.pending = true;
            let _ = self.pool.dispatch_symbols_change(watch.owner, id);
        }
    }

    pub(super) fn unwatch_document_symbols(
        &mut self,
        id: knot_protocol::SymbolsSubscriptionId,
        owner: ExtensionKey,
    ) {
        if self
            .symbol_watches
            .get(&id)
            .is_some_and(|watch| watch.owner == owner)
        {
            self.symbol_watches.remove(&id);
        }
    }

    pub(super) fn acknowledge_document_symbols(
        &mut self,
        id: knot_protocol::SymbolsSubscriptionId,
        owner: ExtensionKey,
    ) {
        if let Some(watch) = self
            .symbol_watches
            .get_mut(&id)
            .filter(|watch| watch.owner == owner)
        {
            watch.pending = false;
        }
    }

    pub(super) fn track_buffer(
        &mut self,
        model: &Entity<crate::app::model::Buffer>,
        cx: &mut Context<Self>,
    ) -> knot_protocol::BufferHandle {
        let buffer = self.buffers.open_buffer(model);
        self.buffer_observers.entry(buffer).or_insert_with(|| {
            let _ = self.buffers.drain_model_changes(model, cx);
            cx.observe(model, move |this, model, cx| {
                this.route_model_changes(&model, cx);
                this.persist_buffer_changed(buffer, cx);
                if !model.read(cx).is_open() {
                    this.buffer_observers.remove(&buffer);
                }
                application_changed(cx);
            })
        });
        buffer
    }

    pub(super) fn route_model_changes(
        &mut self,
        model: &Entity<crate::app::model::Buffer>,
        cx: &mut App,
    ) {
        for dispatch in self.buffers.drain_model_changes(model, cx) {
            let _ = self.pool.dispatch_buffer_change(
                ExtensionKey::new(dispatch.extension, dispatch.lifecycle),
                dispatch.subscription,
                dispatch.change,
            );
        }
    }

    /// Track the buffer of every document and of every editor a window shows,
    /// including those outside document identity.
    pub(super) fn tracked_buffers(
        &mut self,
        cx: &mut Context<Self>,
    ) -> HashMap<gpui::EntityId, knot_protocol::BufferHandle> {
        use crate::app::documents::ApplicationDocuments;
        let mut models = cx
            .try_global::<ApplicationDocuments>()
            .map(|global| global.0.clone())
            .map(|documents| {
                documents
                    .read(cx)
                    .documents()
                    .map(|document| document.model().clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for window in product::windows(cx) {
            models.extend(window.read(cx).editor_models(cx));
        }
        let buffers = models
            .iter()
            .map(|model| (model.entity_id(), self.track_buffer(model, cx)))
            .collect::<HashMap<_, _>>();
        for model in &models {
            self.route_model_changes(model, cx);
        }
        buffers
    }

    /// The presentation `target` names as the snapshot describes it.
    pub(crate) fn presentation_info(
        &mut self,
        target: &knot_protocol::PresentationTarget,
        cx: &mut Context<Self>,
    ) -> Option<knot_protocol::PresentationInfo> {
        let buffers = self.tracked_buffers(cx);
        product::windows(cx)
            .into_iter()
            .map(|window| {
                window
                    .read(cx)
                    .application_window(window.entity_id(), &buffers, cx)
            })
            .flat_map(|window| window.panes)
            .flat_map(|pane| pane.tabs)
            .find(|tab| &tab.target == target)
    }

    pub(super) fn application_snapshot(
        &mut self,
        cx: &mut Context<Self>,
    ) -> knot_protocol::ApplicationSnapshot {
        use crate::app::documents::ApplicationDocuments;
        use knot_protocol::ApplicationSnapshot;
        let Some(documents) = cx
            .try_global::<ApplicationDocuments>()
            .map(|global| global.0.clone())
        else {
            return ApplicationSnapshot::default();
        };
        let buffers = self.tracked_buffers(cx);
        let document_infos = documents
            .read(cx)
            .documents()
            .map(|document| {
                application_document_info(document, buffers[&document.model().entity_id()], cx)
            })
            .collect();
        let active = product::active_window(cx).map(|window| window.entity_id());
        let notifications = cx
            .try_global::<notifications::ApplicationNotifications>()
            .map(|global| {
                global
                    .0
                    .notices()
                    .iter()
                    .map(|notice| notice.info())
                    .collect()
            })
            .unwrap_or_default();
        let mut snapshot = ApplicationSnapshot {
            documents: document_infos,
            notifications,
            launched: cx.has_global::<ApplicationLaunched>(),
            ..Default::default()
        };
        for window in product::windows(cx) {
            let info = window
                .read(cx)
                .application_window(window.entity_id(), &buffers, cx);
            if active == Some(window.entity_id()) {
                snapshot.active_window = Some(info.target.clone());
                snapshot.active_target = info.current_target.clone();
            }
            snapshot.windows.push(info);
        }
        snapshot
            .windows
            .sort_by(|a, b| a.target.window.cmp(&b.target.window));
        snapshot
    }

    pub(super) fn refresh_application_observation(&mut self, cx: &mut Context<Self>) {
        self.release_stale_editor_handles(cx);
        let snapshot = self.application_snapshot(cx);
        self.reconcile_folder_configs(&snapshot, cx);
        let events = self.application_observation.commit(snapshot);
        #[cfg(any(test, feature = "test-support"))]
        self.application_events.extend(events.iter().cloned());
        for event in events {
            for (subscription, key) in self.application_observation.subscriptions() {
                let _ = self
                    .pool
                    .dispatch_application_change(key, subscription, event.clone());
            }
        }
        for (owner, registration) in self.semantics.views_shown_changed(cx) {
            self.notify_view_shown(owner, registration);
        }
    }

    /// Tell the owner of a tool window that a window shows or hides it.
    pub(super) fn notify_view_shown(
        &self,
        owner: ExtensionKey,
        registration: knot_protocol::TreeProviderRegistrationId,
    ) {
        let _ = self.pool.dispatch_editor_event(
            owner,
            registration.value(),
            knot_protocol::EditorEvent::ViewShownChanged,
        );
    }

    pub(super) fn publish_application_change(
        &mut self,
        change: knot_protocol::ApplicationChange,
        cx: &mut Context<Self>,
    ) {
        self.refresh_application_observation(cx);
        let event = self.application_observation.push(change);
        #[cfg(any(test, feature = "test-support"))]
        self.application_events.push(event.clone());
        for (subscription, key) in self.application_observation.subscriptions() {
            let _ = self
                .pool
                .dispatch_application_change(key, subscription, event.clone());
        }
    }

    pub(crate) fn observe_setting(
        &mut self,
        setting: String,
        key: ExtensionKey,
    ) -> knot_protocol::SettingsSubscriptionId {
        self.next_setting_observer += 1;
        let subscription = knot_protocol::SettingsSubscriptionId::new(self.next_setting_observer);
        self.setting_observers.insert(subscription, (setting, key));
        subscription
    }

    pub(crate) fn unobserve_setting(
        &mut self,
        subscription: knot_protocol::SettingsSubscriptionId,
        key: ExtensionKey,
    ) -> bool {
        if self
            .setting_observers
            .get(&subscription)
            .is_none_or(|(_, owner)| *owner != key)
        {
            return false;
        }
        self.setting_observers.remove(&subscription);
        true
    }

    /// Queue every observer of `setting` after a committed write or reset.
    pub(crate) fn setting_changed(&self, setting: &str) {
        for (subscription, (observed, key)) in &self.setting_observers {
            if observed == setting {
                let _ = self
                    .pool
                    .dispatch_setting_change(*key, *subscription, setting.to_owned());
            }
        }
    }

    pub(crate) fn report_setting_warning(&mut self, warning: String, cx: &mut Context<Self>) {
        tracing::warn!(target: "knot::config", "{warning}");
        notifications::raise_config_warning(warning.clone(), cx);
        self.setting_warnings.push(warning);
        cx.notify();
    }
}

pub(super) fn application_document_info(
    document: &crate::app::documents::Document,
    buffer: knot_protocol::BufferHandle,
    cx: &App,
) -> knot_protocol::DocumentInfo {
    use crate::app::documents::DocumentState;
    use knot_protocol::{DocumentInfo, DocumentKind, IndentationInfo, IndentationStyle};
    let language = crate::app::languages::effective_language(document.model().read(cx));
    let scope = crate::app::settings::SettingsScope {
        language: Some(language.clone()),
        view: Some("editor".into()),
        document: Some(document.identity().to_string()),
        path: document.resource_uri().map(|uri| uri.decoded_path()),
        resource: document.resource_uri().cloned(),
    };
    DocumentInfo {
        id: document.identity().to_string(),
        title: document.title().to_string(),
        kind: match document.state() {
            DocumentState::Untitled { .. } => DocumentKind::Untitled,
            DocumentState::Destination { .. } => DocumentKind::Destination,
            DocumentState::Persisted { .. } => DocumentKind::Persisted,
        },
        resource_uri: document.resource_uri().map(ToString::to_string),
        dirty: document.is_dirty(cx),
        revision: document.model().read(cx).revision(),
        buffer,
        language,
        indentation: IndentationInfo {
            style: if crate::app::settings::editor_insert_spaces(&scope, cx) {
                IndentationStyle::Spaces
            } else {
                IndentationStyle::Tabs
            },
            indent_size: crate::app::settings::editor_indent_size(&scope, cx),
            tab_size: crate::app::settings::editor_tab_size(&scope, cx),
        },
    }
}
