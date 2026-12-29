//! Lifecycle-owned file watches and index feeds.

use super::*;

/// One lifecycle-owned file watch or index feed; dropping it releases it.
pub(super) struct FileWatch {
    pub(super) owner: ExtensionKey,
    /// Whether entries `files.hidden` names are reported too.
    pub(super) include_hidden: bool,
    pub(super) _feed: FileFeed,
    pub(super) _task: Task<()>,
}

/// What a [`FileWatch`] receives its batches from.
pub(super) enum FileFeed {
    Watch {
        _subscription: knot_model::watch::WatchSubscription,
    },
    Index {
        _subscription: knot_model::files::IndexSubscription,
    },
}

#[cfg(test)]
pub(crate) fn file_watch_count(cx: &App) -> usize {
    entity(cx).map_or(0, |host| host.read(cx).file_watches.len())
}

impl ProductExtensionHost {
    /// Starts reporting batches under `uri` to the caller's listener, with a
    /// future that resolves once the watch is live.
    pub(crate) fn watch_files(
        &mut self,
        uri: knot_model::resource::ResourceUri,
        recursive: bool,
        include_hidden: bool,
        key: ExtensionKey,
        providers: &knot_model::filesystem::FileSystemProviderRegistry,
        cx: &mut Context<Self>,
    ) -> Result<
        (
            knot_protocol::WatchSubscriptionId,
            futures::future::BoxFuture<'static, ()>,
        ),
        knot_model::filesystem::ResourceError,
    > {
        use futures::StreamExt as _;

        let registry = cx
            .default_global::<crate::app::file_watch::ApplicationFileWatches>()
            .0
            .clone();
        let (sender, mut batches) = futures::channel::mpsc::unbounded();
        let mut subscription = registry.watch(
            providers,
            uri.clone(),
            recursive,
            Arc::new(move |batch| {
                let _ = sender.unbounded_send(batch);
            }),
        )?;
        self.next_file_watch += 1;
        let id = knot_protocol::WatchSubscriptionId::new(self.next_file_watch);
        let task = cx.spawn(async move |this, cx| {
            while let Some(batch) = batches.next().await {
                // The workspace index learns of the same changes from its own
                // subscription, and a listener that lists what changed reads
                // the index, so the batch reaches the index first.
                let index = cx
                    .update(|cx| crate::app::file_index::ApplicationFileIndex::covering(cx, &uri));
                if let Some(index) = index {
                    index.apply(&batch).await;
                }
                if this
                    .update(cx, |host, cx| host.file_watch_batch(id, batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let live = subscription.live();
        self.file_watches.insert(
            id,
            FileWatch {
                owner: key,
                include_hidden,
                _feed: FileFeed::Watch {
                    _subscription: subscription,
                },
                _task: task,
            },
        );
        Ok((id, live))
    }

    /// Starts passing on each batch `index` applies to the caller's listener,
    /// without the entries `files.hidden` names.
    pub(crate) fn watch_file_index(
        &mut self,
        index: &knot_model::files::FileIndex,
        key: ExtensionKey,
        cx: &mut Context<Self>,
    ) -> knot_protocol::WatchSubscriptionId {
        use futures::StreamExt as _;

        let (sender, mut batches) = futures::channel::mpsc::unbounded();
        let subscription = index.subscribe(Arc::new(move |batch| {
            let _ = sender.unbounded_send(batch);
        }));
        self.next_file_watch += 1;
        let id = knot_protocol::WatchSubscriptionId::new(self.next_file_watch);
        let task = cx.spawn(async move |this, cx| {
            while let Some(batch) = batches.next().await {
                if this
                    .update(cx, |host, cx| host.file_watch_batch(id, batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.file_watches.insert(
            id,
            FileWatch {
                owner: key,
                include_hidden: false,
                _feed: FileFeed::Index {
                    _subscription: subscription,
                },
                _task: task,
            },
        );
        id
    }

    pub(crate) fn unwatch_files(
        &mut self,
        id: knot_protocol::WatchSubscriptionId,
        key: ExtensionKey,
    ) -> bool {
        if self
            .file_watches
            .get(&id)
            .is_none_or(|watch| watch.owner != key)
        {
            return false;
        }
        self.file_watches.remove(&id);
        true
    }

    /// Delivers a batch to its listener, without the entries `files.hidden`
    /// names unless the watch asked for them.
    pub(super) fn file_watch_batch(
        &mut self,
        id: knot_protocol::WatchSubscriptionId,
        batch: Vec<knot_model::resource::ResourceUri>,
        cx: &mut Context<Self>,
    ) {
        let Some((owner, include_hidden)) = self
            .file_watches
            .get(&id)
            .map(|watch| (watch.owner, watch.include_hidden))
        else {
            return;
        };
        let policy = crate::app::settings::files_ignore_policy(cx);
        let uris: Vec<String> = batch
            .iter()
            .filter(|uri| include_hidden || !policy.hides(uri))
            .map(ToString::to_string)
            .collect();
        if !uris.is_empty() {
            let _ = self.pool.dispatch_watch_change(owner, id, uris);
        }
    }
}
