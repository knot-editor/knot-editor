//! Folder configuration lifecycles: one per distinct trusted local workspace
//! root that some window holds, shared by those windows.
//!
//! Once product startup has admitted every package, each such root loads its
//! `.knot/init.js` as a manifest-free lifecycle that holds every entitlement
//! and may import every package's contract module. The lifecycle ends when
//! the last window drops the root or its trust is revoked, and starts afresh
//! when a module under `.knot/` changes. A failure raises a notice, is
//! logged, and ends the lifecycle; the root stays unloaded until its
//! configuration changes.

use std::sync::atomic::Ordering;

use gpui::{Context, Task};
use knot_model::resource::ResourceUri;
use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};

use super::ProductExtensionHost;
use crate::app::folder_config::{self, FolderSources};
use crate::app::notifications;
use crate::app::personal_config::ConfigDiagnostic;

/// The configuration lifecycle of one root.
pub(super) struct FolderConfig {
    root: ResourceUri,
    /// The live lifecycle, none while loading, after a failure, or when the
    /// root has no configuration.
    key: Option<ExtensionKey>,
    _watch: Option<knot_model::watch::WatchSubscription>,
    _watch_task: Option<Task<()>>,
    /// Capture and evaluation of the current load; replacing it cancels the
    /// previous one.
    _load: Option<Task<()>>,
}

impl ProductExtensionHost {
    /// Let folder configurations load, now that every package is admitted.
    pub(super) fn start_folder_configs(&mut self, cx: &mut Context<Self>) {
        self.folder_configs_started = true;
        super::application_changed(cx);
    }

    /// The root whose configuration `key` is.
    pub(super) fn folder_config_root(&self, key: ExtensionKey) -> Option<&ResourceUri> {
        self.folder_configs
            .values()
            .find(|config| config.key == Some(key))
            .map(|config| &config.root)
    }

    /// Start the configuration of every root in `snapshot` that should run
    /// one and is not, and end those of roots that no longer should.
    pub(super) fn reconcile_folder_configs(
        &mut self,
        snapshot: &knot_protocol::ApplicationSnapshot,
        cx: &mut Context<Self>,
    ) {
        if !self.folder_configs_started {
            return;
        }
        let roots: Vec<_> = snapshot
            .windows
            .iter()
            .flat_map(|window| &window.workspace.roots)
            .filter_map(|root| ResourceUri::parse(&root.uri).ok())
            .collect();
        let trust = crate::app::workspace_trust::trust(cx);
        let wanted = knot_model::folder_config::configured_roots(&roots, &trust);
        let ended: Vec<_> = self
            .folder_configs
            .keys()
            .filter(|folder| !wanted.contains_key(*folder))
            .cloned()
            .collect();
        for folder in ended {
            let config = self.folder_configs.remove(&folder).expect("listed above");
            self.end_folder_config(config.key, cx);
        }
        for (folder, root) in wanted {
            if !self.folder_configs.contains_key(&folder) {
                self.folder_configs.insert(
                    folder.clone(),
                    FolderConfig {
                        root: root.clone(),
                        key: None,
                        _watch: None,
                        _watch_task: None,
                        _load: None,
                    },
                );
                self.watch_folder_config(&folder, root, cx);
            }
        }
    }

    fn end_folder_config(&mut self, key: Option<ExtensionKey>, cx: &mut Context<Self>) {
        if let Some(key) = key {
            let _ = self.pool.unload(key);
            self.remove_lifecycle(key, cx);
        }
    }

    /// Load `folder`'s configuration once its watch runs, so no change goes
    /// unseen, and again whenever one of its modules changes. A root that
    /// cannot be watched loads at once.
    fn watch_folder_config(&mut self, folder: &str, root: ResourceUri, cx: &mut Context<Self>) {
        use futures::StreamExt as _;

        let registry = cx
            .default_global::<crate::app::file_watch::ApplicationFileWatches>()
            .0
            .clone();
        let providers = crate::app::product::KnotWindow::filesystems(cx);
        let (sender, mut batches) = futures::channel::mpsc::unbounded();
        let watched = root.clone();
        let watch = registry.watch(
            &providers,
            root.clone(),
            true,
            std::sync::Arc::new(move |batch: Vec<ResourceUri>| {
                if batch
                    .iter()
                    .any(|uri| knot_model::folder_config::is_config_change(&watched, uri))
                {
                    let _ = sender.unbounded_send(());
                }
            }),
        );
        let mut watch = match watch {
            Ok(watch) => watch,
            Err(error) => {
                tracing::warn!(
                    target: "knot::config",
                    "cannot watch the folder configuration of {root}: {error}"
                );
                self.load_folder_config(folder, cx);
                return;
            }
        };
        let live = watch.live();
        let folder = folder.to_owned();
        let task = cx.spawn({
            let folder = folder.clone();
            async move |this, cx| {
                live.await;
                if this
                    .update(cx, |host, cx| host.load_folder_config(&folder, cx))
                    .is_err()
                {
                    return;
                }
                while batches.next().await.is_some() {
                    if this
                        .update(cx, |host, cx| host.load_folder_config(&folder, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
        if let Some(config) = self.folder_configs.get_mut(&folder) {
            config._watch = Some(watch);
            config._watch_task = Some(task);
        }
    }

    /// End `folder`'s lifecycle, if it runs, and load its configuration from
    /// disk into a fresh one.
    fn load_folder_config(&mut self, folder: &str, cx: &mut Context<Self>) {
        let Some(config) = self.folder_configs.get_mut(folder) else {
            return;
        };
        let previous = config.key.take();
        let root = config.root.clone();
        self.end_folder_config(previous, cx);
        let Ok(path) = root.as_url().to_file_path() else {
            return;
        };
        let capture = cx
            .background_executor()
            .spawn(async move { folder_config::capture(&path) });
        let folder_key = folder.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let sources = match capture.await {
                Ok(Some(sources)) => sources,
                Ok(None) => return,
                Err(diagnostic) => {
                    let _ = this.update(cx, |host, cx| {
                        host.folder_config_failed(&folder_key, None, &diagnostic, cx)
                    });
                    return;
                }
            };
            let directory = sources.directory.clone();
            let started = this.update(cx, |host, cx| {
                host.start_folder_lifecycle(&folder_key, &sources, cx)
            });
            let (key, execution) = match started {
                Ok(Ok(started)) => started,
                Ok(Err(cause)) => {
                    let diagnostic = ConfigDiagnostic::new(None, &directory, cause);
                    let _ = this.update(cx, |host, cx| {
                        host.folder_config_failed(&folder_key, None, &diagnostic, cx)
                    });
                    return;
                }
                Err(_) => return,
            };
            if let Err(error) = execution.await {
                let diagnostic = sources.diagnostic(&error);
                let _ = this.update(cx, |host, cx| {
                    host.folder_config_failed(&folder_key, Some(key), &diagnostic, cx)
                });
            }
        });
        if let Some(config) = self.folder_configs.get_mut(folder) {
            config._load = Some(task);
        }
    }

    /// Load `sources` as `folder`'s lifecycle and start evaluating its entry.
    fn start_folder_lifecycle(
        &mut self,
        folder: &str,
        sources: &FolderSources,
        cx: &mut Context<Self>,
    ) -> Result<(ExtensionKey, knot_host::pool::ExtensionExecution), String> {
        let mut graph = sources.graph.clone();
        for package in self.contract_packages.values() {
            let contract = package
                .manifest
                .contract
                .as_deref()
                .expect("contract packages publish a contract");
            let main = package
                .manifest
                .main
                .as_deref()
                .expect("contract packages declare main");
            graph = graph.with_dependency(
                &package.manifest.name,
                &package.module_root()?,
                main,
                contract,
                &package.sources,
            )?;
        }
        let id = self.next_extension_id.fetch_add(1, Ordering::Relaxed);
        assert_ne!(id, u64::MAX, "extension identity exhausted");
        let key = ExtensionKey::new(ExtensionId::new(id), ExtensionLifecycleId::new(1));
        let root = &self.folder_configs[folder].root;
        let config = knot_host::pool::ExtensionConfig::named(
            &format!("folder-config:{}", root.display_path()),
            &folder_label(root),
        );
        let execution = self
            .pool
            .load_package(key, config, graph)
            .map_err(|error| error.to_string())?;
        self.admit_lifecycle(key);
        let config = self.folder_configs.get_mut(folder).expect("checked above");
        config.key = Some(key);
        folder_config::update_owner_scope(cx, |owners| owners.admit(key, &config.root));
        Ok((key, execution))
    }

    /// Log and raise `diagnostic`, and end `folder`'s lifecycle `key`.
    fn folder_config_failed(
        &mut self,
        folder: &str,
        key: Option<ExtensionKey>,
        diagnostic: &ConfigDiagnostic,
        cx: &mut Context<Self>,
    ) {
        let Some(config) = self.folder_configs.get(folder) else {
            return;
        };
        let label = folder_label(&config.root);
        if key.is_some() && config.key == key {
            self.end_folder_config(key, cx);
        }
        let mut location = diagnostic.path.display().to_string();
        if let Some(line) = diagnostic.line {
            location.push_str(&format!(":{line}"));
            if let Some(column) = diagnostic.column {
                location.push_str(&format!(":{column}"));
            }
        }
        tracing::error!(
            target: "knot::config",
            "{label} failed: {location}: {}",
            diagnostic.cause
        );
        notifications::raise(
            notifications::NoticeSpec {
                message: format!("{label} failed: {location}: {}", diagnostic.cause),
                title: None,
                severity: notifications::Severity::Error,
                auto_dismiss: Some(false),
                actions: vec![notifications::action("Open Log", "app.open-log")],
                target: None,
                source: "Knot".into(),
                system: None,
            },
            cx,
        );
    }

    /// Each configured root, with whether its lifecycle is live.
    #[cfg(test)]
    pub(crate) fn folder_config_states(&self) -> std::collections::BTreeMap<String, bool> {
        self.folder_configs
            .iter()
            .map(|(folder, config)| (folder.clone(), config.key.is_some()))
            .collect()
    }

    /// Forget that `key` runs a folder configuration, as its lifecycle ended.
    pub(super) fn remove_folder_config_lifecycle(&mut self, key: ExtensionKey, cx: &mut gpui::App) {
        for config in self.folder_configs.values_mut() {
            if config.key == Some(key) {
                config.key = None;
                folder_config::update_owner_scope(cx, |owners| owners.remove(key));
            }
        }
    }
}

/// How notices and logs name the configuration of `root`.
pub(super) fn folder_label(root: &ResourceUri) -> String {
    format!("Folder configuration of {}", root.display_path())
}
